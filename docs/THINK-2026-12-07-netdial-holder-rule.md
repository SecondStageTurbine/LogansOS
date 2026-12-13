<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: K0, who may hold a dial capability (the holder rule)

Status: design note, revision 4, nothing built. By Seat D.

**Revisions:**
- **r2** (`c8b8a30d`) folded in relay 787's two fails (Atlas, `Plans/RETURN-2026-12-07-netdial-by-kind-think-atlas.md`,
  items 3 and 6), as the PM asked.
- **r3** (`535240b4`) answered relay 794 (Atlas, `Plans/RETURN-2026-12-07-netdial-holder-rule-think-atlas.md`, a read of
  r1 at `8f24460f`). Items 5 and 6 passed. What r3 changes:
  - **794 item 1:** the identity of a process not started from a resolved module, and init's own source (§1);
  - **794 item 2:** the collision test runs over every staged image (§5);
  - **794 item 3:** a control per refusal, and legs for rows 2 and 4 (§5);
  - **794 item 4:** the split between the grant syscalls and `complete_grant` (§2);
  - the prior-art survey (§5a);
  - the installer gate's name question (§1a).
- **r4** (this one) answers relay 837 (Atlas, `Plans/RETURN-2026-12-13-netdial-holder-rule-reread-atlas.md`). Five
  items closed. The two open points are now built on main's own fix, ahead of the table (branch
  `claude/exact-module-lookup`), and this note points at it:
  - **item 2:** the inventory covers every input `write_limine_conf` writes a module line from (§5);
  - **item 3:** X6 stages the colliding path **first**, so the old and new lookups differ (§5).

On 2026-12-07 the PM accepted K0 in principle, both as the by-kind rule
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

Source references are to `origin/main` @ `d056118b` (r3's new references: `0473606`).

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
- **When it is set.** Once, at construction, before the process is registered. Nothing writes it after.

**The type (794 item 1):**

```rust
pub enum ModuleIdentity {
    /// The exact path of the boot-module entry this process's ELF came from.
    Loaded(&'static str),
    /// Not started from a resolved module entry: matches no policy row.
    Unknown,
}
```

**Every way a process is constructed gets exactly one of these:**
- **`spawn_user_by_name*`** (every `SYS_SPAWN*` variant) produces `Loaded(path)`. The path is the entry its own exact
  lookup returned, together with the bytes it loads.
- **Init** gets `Loaded("/modules/neo-init")`, from the same kind of exact lookup.
  - Today `kernel/src/main.rs` finds init by suffix (`ends_with("/neo-init")`, 374 and 384).
  - That changes to the exact-path entry lookup, which returns path and bytes together. The kernel then passes
    the entry's path.
  - So init's identity has the same source as every other module's: the boot configuration, through the entry the
    kernel actually loaded. It is not a string the kernel writes by hand.
- **Every other direct caller of `spawn_user(name, bytes, ..)` gets `Unknown`.** `spawn_user` takes the identity as
  a parameter, and only the two paths above pass `Loaded`. The other callers:
  - `kernel/src/main.rs` 335 (`std-real-smoke`);
  - the test harness's real-std and zombie processes (`test_harness.rs` 14998, 15040, 15084, 15135, 49354);
  - any future caller handing over raw bytes.

  None of them carries a resolved path, so none can match a row.
- **Kernel threads have no `Process`,** so they have no identity to check.

**`Unknown` matches no row, by construction:** `decide` takes a `ModuleIdentity` and has no arm for `Unknown` except
refuse. So a process started from raw bytes can neither give nor receive a `NetDial` under the table, whatever name it
was given.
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
| `installer_inheritable_by(name)`, `syscall.rs` 10371-10373, called at 2148 | The **spawn string** `"shell"`, before resolution | Yes: who may inherit the installer | **A latent defect, not exploitable in any image today** (794's side note; see below) |
| `note_arthur_spawned`, `syscall.rs` 2290 (`freeze-watchdog`) | The spawn string `"arthur"` | No: a watchdog liveness note | No authority follows from it. Any process that can spawn the `arthur` module triggers it, which can only affect the watchdog's timing, not grant anything. I'd still move it to the resolved path, in the same change |
| `kill_hold_waiting_worker` / `kill_hold_take`, `process.rs` 5923-5930 | `Process::name == "worker"` | Test-only (`neo-test-kill-ready-in-kernel`) | No: a test seam |
| `deferred_named_for_test`, `process.rs` 3044 | `Process::name` | Test-only | No |

**So no production trust decision on main reads `Process::name`** (794 item 5 confirmed this).

**The installer gate: my answer to the PM's question.** It is a defect on main, latent, and I'd record it.
- **What it does:** the gate authorises by the requested string `"shell"`. The kernel then loads the **first** module
  whose path ends in `/neo-shell` (`find_module_by_path_suffix`, `kernel/src/main.rs` 295-309).
- **Where it would bite:** an image that stages two paths with that suffix, say `/modules/neo-shell` and
  `/modules/x/neo-shell`, would hand the installer to whichever is listed first. That one need not be the shell.
- **Why it isn't exploitable today:** no image xtask builds stages two paths with the same `/neo-<name>` suffix (I
  read `write_limine_conf` and every scenario's staging list). And only init, which holds the installer, reaches the
  gate.
- **So it holds only by convention,** and nothing checks the convention.
- **The fix is K0's two changes:**
  - spawn decides on the resolved entry's exact path, not the requested string;
  - §5's host test fails any staged image with a suffix collision.

  If the PM wants it on main before K0 lands, those two changes are small enough to go on their own, without the
  table.

## 2. The rule

**One table, in a host-testable logic module (`kernel/src/sched/netdial_holders_logic.rs`), decides every transfer of
a `NetDial`.** A transfer is one of:
- spawn inheritance;
- `SYS_GRANT` and `SYS_TRY_GRANT` (donor side);
- `complete_grant` (recipient side, inside its existing `CAP_GRAPH` section, CP-87).

Each row gives: the path, the donor module, the recipient module, and whether the recipient's copy keeps `GRANT`.

**Where each part of a row is checked (794 item 4).** A grant syscall knows its donor but not its recipient: the
recipient is whoever calls `SYS_RECV_GRANT` on the channel later (`syscall.rs` 9413-9498). So the check is split:
- **Spawn knows both ends** (the caller, and the resolved child entry) before it installs. It checks the full row:
  donor, recipient and path. A transfer outside the table gets `EPERM`, before the rights checks.
- **`SYS_GRANT` and `SYS_TRY_GRANT`** check the donor only: is the caller's module the donor of any `Grant` row?
  - That runs before the rights checks, inside the shared `grant_source_check` (PR #214).
  - A donor no row allows, such as Arthur, the broker or the browser, gets `EPERM`, and the parked receiver fails.
  - An allowed donor passes on to the rights checks as today.
- **`complete_grant`** checks the full row: donor and recipient modules, with the path `Grant`.
  - It runs inside its existing `CAP_GRAPH` section, where both processes are pinned (CP-87), and before the install.
  - A pair outside the table gets `GrantorMissingGrant`. That maps, as today, to the donor's `EBADF` and the
    recipient's `EPIPE`.
  - **This check binds the recipient,** so the shell granting to anything but Arthur is refused here, never at the
    donor.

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
- `decide(path, donor, recipient)` for every row, and for an unlisted donor, an unlisted recipient, `Unknown` on
  either side, and a wrong path;
- `donor_may_grant(donor)`, the syscalls' half, for every `Grant` row's donor and for every other module;
- the pin of the four rows.

**Every staged image, every input (794 item 2; 837 item 2).** This part is built on its own, as main's fix for the
latent defect in §1a (`claude/exact-module-lookup`). K0 builds on it.
- **One renderer.** `write_limine_conf` renders through `render_limine_conf(base, &LimineInputs)`. Every input that
  a module line depends on is a field:
  - the scenario;
  - the firmware blob;
  - the login-cut step module;
  - the model modules;
  - the installer bundle;
  - the vocab;
  - the resolution;
  - persist, and its try-default.

  Nothing else writes a module line.
- **One source for spawnable modules.** `spawn_module_extras(scenario)` gives a scenario's extra `/modules/neo-*`
  paths: the std-real ELFs, the fetch broker and content process, and the fault probes. `staged_module_paths` is the
  base conf's spawnable modules plus those.
- **The check runs on the final text, every boot entry.** A persist image's try entry repeats the first entry's
  modules, so the check is per entry. `check_spawn_modules` refuses, and the build fails, if:
  - a `/neo-` module isn't exactly `/modules/neo-<name>`;
  - two paths share a `/neo-<name>` ending;
  - a spawn name matches more than one module;
  - the entry's spawnable modules differ from `staged_module_paths`.
- **The host test renders every image through the writer itself:**
  - the product image and every `TEST_SCENARIOS` entry;
  - each across 32 combinations of the other inputs;
  - each checked as above.

  A new conditional staging path either adds a field to `LimineInputs`, which the test then enumerates, or its line
  fails the final check.
- **K0 adds the row check:** every row whose feature a build enables names a path present in that image.

**Scenario `netdial_holders`, with its control `netdial_holders_off`** (the same legs, the same features, except
`netdial-holders` off). Both kernels also have `neo-test` (row 4 is compiled) and `net-dial-cap`.

**What a control proves (794 item 3):** every refusal leg is built so that **the same operation succeeds on the off
kernel**. So a refusal on the on kernel can only come from the table.
- **Every copy in a refusal leg carries `GRANT`.** The rights rule therefore allows the transfer, and only the table
  can refuse it.
- **That needs a test seam** (`neo-test-netdial-holders`, both kernels): a `GRANT`-bearing `NetDial`, minted as a
  child of init's root, is installed into a named process at spawn. It is a kernel install, not a transfer.

| Leg | What | On | Off |
|---|---|---|---|
| R1 (row 1) | Init spawns `shell` (a shell-shaped worker build staged as `/modules/neo-shell`) with its root | Copy has `GRANT` | Copy has `GRANT` |
| R2 (row 2) | That shell grants a GRANT-bearing child to `arthur` (an Arthur-shaped worker staged as `/modules/neo-arthur`), receiving with full rights | Installed, **without** `GRANT` | Installed, **with** `GRANT` |
| R3 (row 3) | Init spawns `fetch-broker` with its root | Copy lacks `GRANT`; the broker's self-check says so | Copy has `GRANT` |
| R4 (row 4) | Init spawns `worker` with its root | Copy lacks `GRANT` | Copy has `GRANT` |
| X1, spawn outside the table | Init spawns `arthur` with its root (Arthur takes one only by row 2's grant) | `EPERM` | ok, with `GRANT` |
| X2, a disallowed donor at the syscall | The seam gives the broker a `GRANT`-bearing copy; the broker grants it to a parked `worker` | `EPERM` from `SYS_GRANT`, before the rights checks; the receiver fails | ok; the worker gets it |
| X3, the same with `SYS_TRY_GRANT` | As X2 | `EPERM` | ok |
| X4, an allowed donor and a disallowed recipient (only `complete_grant` can see it) | The shell grants its `GRANT`-bearing copy to a parked `worker`, not Arthur | The shell's `SYS_GRANT` passes the donor check, and `complete_grant` refuses: donor `EBADF`, recipient `EPIPE`, nothing installed | ok |
| X5, `Unknown` identity | The kernel harness starts a raw-bytes process (`spawn_user` with `Unknown`) and the seam gives it a `GRANT`-bearing copy. It grants to a parked `worker` | `EPERM` at the donor | ok |
| X6, a suffix collision (837 item 3) | The image stages a decoy `/modules/x/neo-shell` **before** `/modules/neo-shell`, so a first-suffix-match resolver would take the decoy. Init spawns `shell` with its root | Spawn's exact lookup loads `/modules/neo-shell`; its `Process::module` is that path; the copy has `GRANT` (row 1). The kernel also prints the suffix lookup's answer, the decoy, so the line shows the two differ | — (the old resolver is gone from main by then; the lookup fix's own scenario `spawn_exact_lookup` is its control: it prints `suffix=/modules/x/neo-worker exact=/modules/neo-worker`) |

**Notes on the legs:**
- **X6 runs only in the scenario.** The check would refuse any other image with that collision. The decoy is the
  check's one named exception, and only in that image, as in `spawn_exact_lookup`.
- **Each line on both kernels is required exactly.** The off kernel's line is the control: it shows every X leg
  succeeding there, so the on kernel's refusals are the table's.
- **787 item 6** (one `complete_grant` check per refused case) is now X4 for the recipient side, and X2, X3 and X5 for
  the donor side. These run through the real syscalls. The r2 seam that skipped the donor check is gone: the split in
  §2 makes each check reachable on its own.

**The by-kind kinds (the installer, the stores, the mount authority, the power cap)** already get one `complete_grant`
call per kind, with a GRANT-bearing source, in the separate fix's scenario `by_kind_refusals`
(`backup/by-kind-refusals`). That is 787 item 6 for them. K0's scenario adds the `NetDial` cases above.

## 5a. Prior art (survey)

**The question:** do other capability systems bind authority to the identity of a loaded image, and how? Nothing is
borrowed: this is our own capability model, and the survey is for the principle. Licences, archive status and last
commits were read from the GitHub REST API on 2026-12-13.

| System | How it decides who may hold or use a capability | Licence (GitHub) | Alive? | Fit | What we take |
|---|---|---|---|---|---|
| Hubris (`oxidecomputer/hubris`) | Tasks are fixed at build time. The app's config names the tasks each task may call (`task-slots`), and the kernel holds no other routing | MPL-2.0 | Active: `7e436988c1` on 2026-12-11; not archived | Close. Identity is the build's task list, as ours is the staged module list | The design: authority from a build-time identity, never a runtime name |
| Tock (`tock/tock`) | An app's identity (`AppId`, `ShortId`) is assigned by a kernel policy from the app's binary headers and credentials, and permission checks key on it | `NOASSERTION` (GitHub reports "Other"; the repo's licence files must be read before any borrowing) | Active: `3a7569fc41` on 2026-12-12; not archived | Close: identity from what was loaded, with an "unknown" case for unverified apps | The design: an explicit `Unknown` that matches no policy |
| Genode (`genodelabs/genode`) | The parent (init) routes each child's session requests by the child's label, from init's configuration | `NOASSERTION` on GitHub (Genode states AGPL-3.0) | **Archived on GitHub** 2026-05-20 (last `0f275e7aaf`); development moved to Codeberg | Partial: policy by label at the parent, not in the kernel | Principle only. Under the AGPL rule, never copied |
| CAmkES (`seL4/camkes-tool`) | The system's components and their connections are declared in a static assembly. Each connection's access (R, W, X) is fixed there, and capabilities are distributed at build | None detected by GitHub (the licence file must be read before any borrowing) | Active: `30f11e27a9` on 2026-11-30; not archived | Partial: fully static, with no runtime grants | The design: the allowed edges are an enumerated table |
| Fuchsia component framework | Capabilities are routed by component manifests, and the identity is the component's URL or moniker | Unavailable: the GitHub mirror returned 404, and fuchsia.dev isn't reachable from this session | Unknown here | Partial | Principle only |

**What the survey changes in K0:**
- **The explicit `Unknown`,** taken from the Tock pattern, is now in §1.
- **The table as the whole of the allowed edges,** checked against what is staged, matches Hubris and CAmkES. Their
  allowed edges come from the build, so §5's every-image test is the analogue of their build-time check.

**Nothing in the survey suggests keying on a runtime name.** Every system ties authority to what was actually loaded
or declared.

The mechanism column is my reading of each system's documented design. The fetch could read only CAmkES's
documentation this session. The licence, liveness and commit columns are the API's values.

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
