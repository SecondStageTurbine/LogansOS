<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: who may hold a dial capability, enforced by kind on every transfer path

Status: design note, nothing built. By Seat D. This is the second of N2's kernel items. The PM ordered it after K1
(2026-12-07), as "by-kind refusals for the dial capability on every transfer path, with a test per kind per path". It
also asked for a statement of who is allowed to hold one. It folds in the asymmetry relay 757 (Atlas) found in the
existing by-kind refusals.

Source references are to `origin/main` @ `0247a683`.

## 1. What is there today

Four paths move a handle from one process to another:
- spawn inheritance (`sys_spawn_impl`, `kernel/src/arch/x86_64/syscall.rs` 2140-2205, shared by every spawn variant);
- `SYS_GRANT` (`sys_grant_impl`, 9413);
- `SYS_TRY_GRANT` (`sys_try_grant_impl`, 6997);
- the install every grant ends in (`complete_grant`, `kernel/src/sched/process.rs` 4209).

The general rule on all four is the rights rule: the source needs `GRANT`. On top of it, some kinds are refused by
kind, so that a capability that somehow carried `GRANT` still couldn't move. The four paths disagree on which kinds:

| Kind | Spawn | `SYS_GRANT` | `SYS_TRY_GRANT` | `complete_grant` |
|---|---|---|---|---|
| `Installer` | refused, except to `shell` (`installer_inheritable_by`, 10371) | refused | refused | — |
| `SystemStore` | refused | refused | refused | — |
| `ArthurStore` | refused | refused | refused | refused |
| `MountAuthority` | refused | refused | **—** | — |
| `PowerControl` | refused | refused | **—** | — |
| `NetDial` | — | — | — | — |

"—" means not refused by kind: the rights rule alone decides.

Atlas's point stands: the minted rights of `MountAuthority` and `PowerControl` lack `GRANT`, so nothing escapes today.
But "refused by kind on every path" isn't true, and nothing says the lists must agree.

## 2. Who holds a `NetDial` today, and how

Read from the code:

| Holder (module) | Gets it by | From | Keeps `GRANT`? | Where |
|---|---|---|---|---|
| `init` (neo-init, which runs the WM) | Kernel mint | — | Yes (the root) | `kernel/src/main.rs` 1190-1194 |
| `shell` | Spawn inheritance | `init` | Yes: it derives per-host scopes and grants them to Arthur | `neo-init/src/main.rs` 144-146, `shell_inherited_handles`; `neo-shell/src/main.rs` 580, 608-623 |
| `arthur` | `SYS_GRANT` | `shell` | No: Arthur receives with `max_rights = USE|REVOKE + DIAL` | `neo-arthur/src/main.rs` 5201-5207 |
| `fetch-broker` | Spawn inheritance today (neo-init's `fetch_broker_tests`, 8681). By grant once N2 lands (A1) | `init` | No | N2 THINK r5 §3.1 |
| `worker`, as an HTTPS or TCP fixture | Spawn inheritance (`https_fetch_tests` 8731, `fetch_broker_tests` 8663, K1's scenario). Under N2, by grant | `init` | Gets it today; doesn't need it (listening needs the root pattern, not `GRANT`) | Test-only |

**Outside the four paths:** N1's kernel harness builds a process's handles directly (`process::spawn_user_by_name`,
`test_harness.rs`). A kernel-internal install isn't a transfer by a process, so it isn't in scope here. Every such
site is under a `neo-test-*` feature.

## 3. The rule

**One table in a host-testable logic module, `kernel/src/sched/cap_transfer_logic.rs`, decides every transfer of a
by-kind capability on all four paths.** Each row gives:
- the kind;
- the path (`Spawn` or `Grant`; both grant syscalls and `complete_grant` are `Grant`);
- the donor module;
- the recipient module;
- whether the recipient's copy keeps `GRANT`.

The rows:

| Kind | Path | Donor | Recipient | Keeps `GRANT` | Compiled |
|---|---|---|---|---|---|
| `NetDial` | Spawn | `init` | `shell` | Yes | `net-dial-cap` |
| `NetDial` | Grant | `shell` | `arthur` | No | `net-dial-cap` |
| `NetDial` | Grant | `init` | `fetch-broker` | No | `net-dial-cap` (N2's A1) |
| `NetDial` | Spawn | `init` | `fetch-broker` | No | `neo-test` only, until N2 moves neo-init's `fetch_broker_tests` to the grant path; then removed |
| `NetDial` | Spawn, Grant | `init` | `worker` | No: listening needs the root pattern, not `GRANT` | `neo-test` only |
| `Installer` | Spawn | `init` | `shell` | as today | `installer` |
| `SystemStore`, `ArthurStore`, `MountAuthority`, `PowerControl` | — | — | — | — | never move |

Every other transfer of a listed kind returns `EPERM`, on every path. Kinds not in the table (channels, processes,
sockets, files, tensors and the rest) keep the rights rule alone, unchanged.

**How each path uses it:**
- **Spawn inheritance** asks with the spawned module's name, which is the `name` the spawn already has, as
  `installer_inheritable_by` does. The donor is the caller's `Process::name`.
- **`SYS_GRANT` and `SYS_TRY_GRANT`** ask on the donor side with `recipient: Any`. A refusal there needs no
  rendezvous. So a donor the table never allows (Arthur, the broker, the browser) fails at once, with
  `fail_recv_grant`, as the existing by-kind arms do.
- **`complete_grant`** asks again with the recipient's `Process::name`, under `CAP_GRAPH` and inside the section that
  already holds the source and recipient (CP-87). This is where the recipient becomes known, so it is the check that
  binds the recipient. The donor-side check is the early refusal.
- **A row that doesn't keep `GRANT`** removes it inside the same install: from `actual` in `complete_grant`, and from
  the child's rights in the spawn's `with_cap`. So the copy never exists with `GRANT`.

**Names are the kernel's module names.** A process can't choose its own: `Process::name` is the name of the module it
was spawned from. That is checked at build, along with the names on every row. So "the recipient is `fetch-broker`"
means the kernel's own `fetch-broker` binary.

The weakness of name rules is that anyone who may spawn `fetch-broker` gets a dial-capable process. The donor column
closes that: only `init` may give one. A name the table doesn't list never receives one, whoever asks.

**Mismatch at build.** The build includes a host test that every name in the table is a module the image registry
ships, so a renamed module fails the test instead of silently losing its row.

## 4. What it changes in behaviour

- **`NetDial`.** Every transfer outside the five rows is refused. That includes:
  - a `GRANT`-bearing copy offered by anyone but `init` or the shell;
  - the shell granting to anything but Arthur;
  - `init` spawning any module but those listed with its root.

  Nothing on main does any of those (§2).
- **`MountAuthority` and `PowerControl`** are now refused by kind on `SYS_TRY_GRANT` and `complete_grant` too. Their
  minted rights lack `GRANT`, so no run on main changes.
- **`Installer`, `SystemStore` and `ArthurStore`** are now refused by kind at `complete_grant` too. Again, no run on
  main changes.

## 5. Kill-switch

Feature `cap-transfer-policy`. Off means today's per-path arms, kept as they are under `not(feature)`, bit for bit as
source behaviour. On, the four paths call `cap_transfer_logic::decide` instead.

**Host test of the table.** One test pins every row and, for each kind and each path, the result for:
- a listed donor/recipient pair;
- an unlisted recipient;
- an unlisted donor.

That gives the "test per kind per path" at the logic level.

## 6. The scenario: `cap_transfer_policy`, and its control

**The kernel feature** is `neo-test-cap-transfer-policy`. It turns on:
- `cap-transfer-policy`;
- `net-dial-cap`;
- `ipc-try-send`;
- `installer`, `system-store`, `arthur-store`, `mount-authority`, `power-cap`.

**A by-kind refusal has to be shown as by kind, not by rights.** A copy without `GRANT` would be refused by the rights
rule anyway, so the scenario needs `GRANT`-bearing copies.
- **A test seam** (`neo-test-cap-transfer-policy` only) mints into init, at boot, a `GRANT`-bearing copy of each
  by-kind capability, beside the real roots. For `NetDial`, init's root already has `GRANT`.
- **Init then tries each kind on each path:**
  - spawn of `worker` with it;
  - `SYS_GRANT` and `SYS_TRY_GRANT` to a `worker` receiver;
  - `complete_grant`'s own refusal, through a second seam that skips the donor-side check for one marked call, as the
    ArthurStore defence-in-depth arm is tested.
- **For `NetDial`,** the allowed rows run too:
  - init spawns `shell`-shaped and `fetch-broker`-shaped recipients and checks that the copy has, or lacks, `GRANT`;
  - a receiver named `worker` is refused outside the test row.
- **Init prints one line per kind,** with each path's result. xtask requires every line exactly.

**The control,** `neo-test-cap-transfer-policy-off`, is the same with the feature off. It must show today's
asymmetry: `MountAuthority` and `PowerControl` accepted by `SYS_TRY_GRANT`, and `NetDial` moved by every path. So the
control proves the on-scenario's refusals come from the table, not from something else.

## 7. Concurrency (pitfall bank)

| Class | This item | Discriminator |
|---|---|---|
| CP-87, revoke walk vs concurrent install | Touches it: `complete_grant`'s new check sits inside the `CAP_GRAPH` section that holds source and recipient. It must not split it | Review of the diff: the check reads `recipient.name`, already pinned, and drops no lock. `cap_graph_revoke`'s grant legs still pass |
| CP-1, lock order | Leave N-A: `decide` is pure, and takes no lock | — |
| CP-91 | Leave N-A: no new drop | — |

## 8. I-14, gate and review

- **I-14.** No driver and no DMA. The paths take only the locks they already take, none of them a governance lock.
- **Gate:** `full-alone`, since `syscall.rs` is a core path.
- **Review:** contained kernel code, so GPT-6-Luna, high. It is Claude-authored security code, so Muse too. The
  checklist includes the weakening item: no existing by-kind arm is dropped. Under the feature each one is a row, and
  the host test pins them.
- **Prior art:** none borrowed. This is our own capability model's rule (the `installer_inheritable_by` pattern,
  generalised).

## 9. Steps

1. The PM reads this note, or routes it for a read.
2. The build, branch-only while landing mode lasts, after K1.
3. N2 then moves the broker's spawn row to its grant row (A1), and drops the spawn row.
