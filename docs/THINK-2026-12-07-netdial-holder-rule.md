<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K0, who may hold a dial capability (the holder rule)

Status: design note, revision 2, nothing built. By Seat D. r2 folds in relay 787's two fails (Atlas,
`Plans/RETURN-2026-12-07-netdial-by-kind-think-atlas.md`, items 3 and 6), as the PM asked. On 2026-12-07 the PM accepted K0 in principle, both as the by-kind rule
for `NetDial` and as D2's answer for N2. The kernel installs a GRANT-less child in the broker at spawn, in place of
A1's grant over a bootstrap channel. Because it is a new kind of kernel policy, a table keyed by module, it gets this
THINK of its own, a cross-family design read before code, and a code review plus a separate-family security read
after.

This note covers what the PM asked for:
- the table's rows, with the reason for each;
- how a module's identity is established, and why a process can't choose it;
- what happens to today's holders;
- how a holder is added;
- the kill-switch.

The `MountAuthority`/`PowerControl` asymmetry in the existing by-kind refusals is a separate small fix, after this
note.

It replaces my earlier `backup/netdial-by-kind` note (`77b2352c`), which assumed A1 and folded in the asymmetry. That
branch stays as a record only.

Source references are to `origin/main` @ `d056118b`.

## 1. The finding that shapes it: a process's name isn't its module today

`Process::name` is `&'static str`, set at spawn by `name_to_static` (`kernel/src/sched/process.rs`, after
`spawn_user_by_name`). It returns `"worker"` or `"init"`, and `"user-process"` for **everything else**. So the shell,
Arthur, the fetch broker and the browser all carry the same name, and a table keyed on it would be meaningless.

**What identifies a module.** `spawn_user_by_name` resolves the caller's string to a boot module: it looks for a
module whose path ends in `/neo-<name>` (`find_module_by_path_suffix`, `kernel/src/main.rs` 295). The module paths
come from the image's boot configuration (`boot/limine.conf`: `boot():/modules/neo-init`, `neo-worker`, `neo-shell`,
`neo-arthur`; xtask stages scenario modules such as `neo-fetch-broker` into the same list). They are `'static` for the
kernel's life.

**So K0's first step is a trusted module identity (787 item 3).** A new field, `Process::module: &'static str`:
- **What it holds.** The path of the boot-module entry the kernel actually loaded the process's ELF from. That is the
  Limine module's `path()` for that entry, or `boot_modules::find`'s entry under `model-boot-module`. It is not the
  caller's string.
  - The lookup changes from `find_module_by_path_suffix(suffix) -> bytes` to a form that returns the entry, path and
    bytes together, so the identity and the code can't come from two lookups.
  - `kernel/src/main.rs` 295 and the `boot_modules` twin.
- **When it is set.** Once, in `spawn_user_by_name*`, before the process is registered. Nothing writes it after.
  - `Process::new_user` takes it.
  - `init` and kernel threads get their fixed names (`/modules/neo-init`, or empty for kernel threads).
- **Why a process can't choose it.** A process chooses which shipped module to start. It can't choose what that module
  is called, or make a module that isn't in the image: the paths come from the boot configuration and xtask's
  staging.
- **Exact match.** The lookup is by suffix today. So for any module a policy names, the match must be exact
  (`/modules/neo-<name>`), and a host test checks that no two staged module paths share a policy row's suffix.
- **Where it's used.** Every place on main that decides by a module name today switches to `Process::module`, or to
  the resolved entry at spawn:
  - `installer_inheritable_by(name)` (`syscall.rs` 10371): spawn compares the resolved entry's path, not the
    caller's string;
  - K0's table, at spawn and in `complete_grant`.

## 1a. What on main decides by a name today (the PM's question)

Read across `kernel/src` for every comparison of a process name or spawn string:

| Where | What it compares | A trust decision? | Wrong in the same way? |
|---|---|---|---|
| `installer_inheritable_by(name)`, `syscall.rs` 10371-10373, called at 2148 | The **spawn string** `"shell"`, before resolution | Yes: who may inherit the installer | **Not wrong today.** The string resolves deterministically to the module whose path ends in `/neo-shell`, and only an `Installer` holder (init) reaches the check. It is **fragile**: it trusts that suffix lookup to be unique, which nothing checks. K0 moves it to the resolved path, with the exact-match test |
| `note_arthur_spawned`, `syscall.rs` 2290 (`freeze-watchdog`) | The spawn string `"arthur"` | No: a watchdog liveness note | No authority follows from it. Any process that can spawn the `arthur` module triggers it, which can only affect the watchdog's timing, not grant anything. I'd still move it to the resolved path, in the same change |
| `kill_hold_waiting_worker` / `kill_hold_take`, `process.rs` 5923-5930 | `Process::name == "worker"` | Test-only (`neo-test-kill-ready-in-kernel`) | No: a test seam |
| `deferred_named_for_test`, `process.rs` 3044 | `Process::name` | Test-only | No |

**So no production trust decision on main reads `Process::name`.** The one real decision, the installer, reads the
spawn string, which is correct but rests on an unchecked uniqueness. That is a fragility to fix with K0, not a defect
on main to record separately. If the PM would rather record it anyway, it is the installer row above.

## 2. The rule

**One table, in a host-testable logic module (`kernel/src/sched/netdial_holders_logic.rs`), decides every transfer of
a `NetDial`.** A transfer is one of:
- spawn inheritance;
- `SYS_GRANT` and `SYS_TRY_GRANT` (donor side);
- `complete_grant` (recipient side, inside its existing `CAP_GRAPH` section, CP-87).

Each row gives: the path, the donor module, the recipient module, and whether the recipient's copy keeps `GRANT`.
Every other transfer of a `NetDial` returns `EPERM`, before the rights checks, as the existing by-kind arms do.

| # | Path | Donor | Recipient | Keeps `GRANT` | Compiled | Reason |
|---|---|---|---|---|---|---|
| 1 | Spawn | `/modules/neo-init` | `/modules/neo-shell` | yes | `net-dial-cap` | The shell derives per-host scopes and grants them to Arthur (`neo-shell/src/main.rs` 580, 608-623). It needs `GRANT` for that |
| 2 | Grant | `/modules/neo-shell` | `/modules/neo-arthur` | no | `net-dial-cap` | Arthur's approved network grants (`neo-arthur/src/main.rs` 5201-5207). Arthur passes nothing on |
| 3 | Spawn | `/modules/neo-init` | `/modules/neo-fetch-broker` | no | `net-dial-cap` | D2: the broker serves one content process. With `GRANT` stripped at install, it never holds a delegable dial capability (no derive-and-close window) |
| 4 | Spawn | `/modules/neo-init` | `/modules/neo-worker` | no | `neo-test` only | The HTTPS and TCP fixtures. Listening needs the root pattern (and, with K1, `LISTEN`), not `GRANT` |

**The `GRANT` strip happens inside the install.** At spawn, the child's copy is built by `with_cap(.., rights)`
(`syscall.rs` 2191-2200), and a row without `GRANT` builds it without the bit. In `complete_grant` it is taken out of
`actual`. So no copy ever exists with `GRANT` where its row says not. The donor's copy stays its parent, so the donor
can revoke it.

**Spawn still needs `GRANT` on the donor's copy,** the general rule. Rows 1, 3 and 4 have it, because init holds the
root.

**Why the donor column matters.** Without it, anyone who may spawn `fetch-broker` gets a dial-capable process. With
it, only `init` can give one, and only the shell can grant one on, and only to Arthur.

## 3. Today's holders, and what happens to each

| Holder | Today | Under K0 |
|---|---|---|
| `init` | Kernel mint (`kernel/src/main.rs` 1190-1194) | Unchanged: a mint isn't a transfer |
| `shell` | Spawn from init, with `GRANT` | Row 1: unchanged |
| `arthur` | Grant from the shell, without `GRANT` | Row 2: unchanged |
| `fetch-broker` | Spawn from init **with** `GRANT`. The broker derives and closes (`fetch-broker/src/main.rs` 112-141) | Row 3: installed without `GRANT`. The broker's derive-and-close goes: it derives its request root, without `LISTEN` (K1), from what it was given. Its self-check asserts `GRANT` is absent |
| `worker` fixtures | Spawn from init with `GRANT` | Row 4: without `GRANT`, test-only |
| N1's kernel harness | Builds handles directly (`spawn_user_by_name` from kernel code, `test_harness.rs`) | Not a process transfer, so not in scope. It installs the broker's capability without `GRANT`, to match row 3 |

**Anything else is refused.** That includes:
- a `NetDial` offered by Arthur, the broker or the browser;
- the shell granting to anything but Arthur;
- init spawning any other module with one.

Nothing on main does any of these (read across `userland/` for every `NetDial`, `sys_net_dial*` and spawn with a dial
handle).

## 4. Adding a holder

A new holder is a new row, and only a row: a change to `netdial_holders_logic.rs`, in a PR that:
- names the module, the donor, the path and the `GRANT` choice, with the reason;
- updates the host test that pins the table (§5). The test fails on any row it doesn't list, so a row can't be added
  silently;
- gets the security read (the separate family) like this note.

A test-only row is compiled under `neo-test` and is listed in the pin as test-only. `product_features_tests` already
proves no product kernel reaches `neo-test`.

## 5. Proof

**Kill-switch.** Feature `netdial-holders` (implies `net-dial-cap`). Off is today's rights-only behaviour, bit for bit
as source behaviour. `Process::module` is recorded either way, since it is only data.

**Host tests:**
- `decide(path, donor, recipient)` for every row, and for an unlisted donor, an unlisted recipient and a wrong path;
- the pin of the four rows;
- that every row's module is one xtask stages into an image (`/modules/neo-<name>`: `boot/limine.conf`'s list, plus
  the scenario modules xtask adds, such as `neo-fetch-broker`), and that no two staged module paths share a row's
  suffix.

**Scenario `netdial_holders`,** with a control, `netdial_holders_off`, using the same legs on a kernel with the
feature off:

| Leg | On | Off |
|---|---|---|
| Row 1: init spawns the shell (a shell-shaped worker build named `shell` in the scenario) with its root | the copy has `GRANT` | the same |
| Row 3: init spawns the broker with its root | the copy lacks `GRANT`, and the broker's self-check says so | the copy has `GRANT` |
| A non-row spawn: init spawns `worker` with its root (row 4 not compiled in this scenario's feature) | `EPERM` | ok |
| A non-row grant: init grants to a receiver | `EPERM` at the donor | ok |
| The wrong donor: the broker grants its copy on | `EPERM` | `EPERM` by rights (it has no `GRANT` on): the control shows the by-kind refusal is the first check, not the only one |
| `complete_grant`'s check, **once per refused case** (787 item 6): through a test seam that skips the donor check for one marked call, a GRANT-bearing `NetDial` is offered to each recipient the table refuses (a browser-shaped module, a plain worker, the broker by grant) and from each donor it refuses (Arthur, the broker) | `EPERM` at the install, for each, named per case | each installs |
| The identity can't be chosen: a process spawns a module by a name that suffix-matches no row | refused | ok |
| The identity is the loaded entry: the scenario stages a module whose path differs from its spawn string only in a suffix collision, and spawns it | its `Process::module` is the exact staged path, and no row matches it | n/a |

**The by-kind kinds (the installer, the stores, the mount authority, the power cap)** already get one `complete_grant`
call per kind, with a GRANT-bearing source, in the separate fix's scenario `by_kind_refusals`
(`backup/by-kind-refusals`). That is 787 item 6 for them. K0's scenario adds the `NetDial` cases above.

## 6. Concurrency, I-14, gate, review

- **CP-87.** The recipient check sits inside `complete_grant`'s `CAP_GRAPH` section, reading `recipient.module`,
  already pinned. It doesn't split the section.
- **CP-1.** `decide` is pure, and adds no lock.
- **I-14.** No driver and no DMA.
- **Gate:** `full-alone` (`syscall.rs`, `process.rs`).
- **Review:**
  - a cross-family design read of this note first;
  - code review, GPT-6-Luna, high;
  - the security read, Muse.

## 7. Order

The PM's order:
1. K0's THINK (this note), then K1's (re-read pending).
2. The asymmetry fix.
3. K0 and K1 code, after their reads.
4. The product-features guard.
5. N2.

N2's broker then takes its capability at spawn (row 3) instead of by A1's grant.
