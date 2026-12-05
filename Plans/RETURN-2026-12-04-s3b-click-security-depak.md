<!-- SPDX-License-Identifier: CC-BY-4.0 -->
This security read stood in for Muse.

# RETURN: OT-61 S3b — security read of the input grant (Depak, standing in for Muse)

**Reviewed head:** `e56787908` on `claude/ot61-s3b-click`, range `51c6cff4..e56787908` (stacked on #151).
Read against `docs/THINK-2026-12-04-ot61-s3b-click-input-path.md` and the parent
`docs/THINK-2026-12-04-ot61-s3-render-loop.md` §7. The author is a Claude seat; this is the cross-family security
read. Full-tier evidence is the dispatch's run 47415585579 (4 shards, `script_click_smoke` in shard 2); I did not
reproduce it here. The post-rebase tree-identity check is the PM's.

## 1. PASS — only the WM holds the input system

**Where it is minted.** `process::root_input_system_cap` (`kernel/src/sched/process.rs:1526-1531`) is kernel-only,
with a fresh `cap_id` and `input_system_rights()`; that function is exactly `USE|SYSTEM`, no `DERIVE`, no `GRANT`
(`kernel/src/sched/process.rs:443-445`). The `Handle::InputSystem` comment states the same and that there is no
create syscall (`kernel/src/sched/process.rs:1036-1039`).

**Product.** `root_inherited_caps` (neo-init's root table, `kernel/src/main.rs:1094-1122`) pushes it only in the
`desktop-session` + `atrium-pointer-forward` arm (`kernel/src/main.rs:1141-1146`) or, for the keyboard route, the
`atrium-compositor-g1` arm (`kernel/src/main.rs:1170-1178`); both target neo-init. Neo-init is the WM: it claims
the pointer route itself and logs `authority=input-system policy=wm`
(`userland/neo-init/src/desktop_session.rs:7464-7467`). The browser content process mints its own focus and gives
the WM only the ACTIVATE sibling (`userland/layout-smoke/src/browser.rs:226-235`); it never has the input system.

**Test.** The harness spawns the stand-in WM with `[channel end, root_input_system_cap()]`
(`kernel/src/test_harness.rs:3906-3914`), and the probe with `[root_browser_runtime_cap(), channel end]` only
(`kernel/src/test_harness.rs:3916-3923`). The no-grant leg is spawned with `&[]`
(`kernel/src/test_harness.rs:3886`).

**Nothing passes it on.** All three transfer paths require a meta-right the cap lacks: `SYS_GRANT` requires
`GRANT` (`kernel/src/arch/x86_64/syscall.rs:9240`; `SYS_TRY_GRANT` at `:6943`), `SYS_DERIVE` requires `DERIVE`
(`kernel/src/sched/process.rs:3603-3608`), and `SYS_SPAWN` inherits a handle only when it carries `GRANT`
(`kernel/src/arch/x86_64/syscall.rs:2155`), otherwise `EPERM` (`:2163`). `holds_input_system` accepts only the
exact kind + `USE` + `SYSTEM` (`kernel/src/sched/process.rs:2360-2366`). There is no fork/dup. The harness's
install is the kernel's own grant, not a user `SYS_SPAWN`; once the WM holds it, it has no path to pass it on. A
content process that got this cap could take every key (parent THINK §7); the rights make that non-delegable by
construction.

## 2. PASS — the activator is ACTIVATE-only

**Mint.** `sys_input_focus_mint_activator_impl` requires `RECEIVE` on the source focus
(`kernel/src/arch/x86_64/syscall.rs:9982-9992`) and installs `compositor_input_focus_rights()` =
`USE|GRANT, ACTIVATE` (`kernel/src/sched/process.rs:370-374`; install at `syscall.rs:10013`). The probe's own
sibling therefore still carries `GRANT`; the WM's copy must come from the grant.

**Grant.** The probe offers `META_USE` + `ACTIVATE` over the channel
(`userland/script-closure-probe/src/script_click.rs:205-213`), and the WM asks for at most `USE|ACTIVATE` on
receive (`userland/neo-worker/src/click_wm.rs:99-102`). `complete_grant` installs
`source_rights ∩ offered ∩ max_rights` (`kernel/src/sched/process.rs:4104-4107`), so the WM's handle is
`USE|ACTIVATE`: semantic rights exactly ACTIVATE, no `RECEIVE`, no `GRANT`, no `DERIVE`.

**It cannot read input.** `sys_input_focus_recv_impl` requires `RECEIVE` and explicitly refuses a handle that
also carries `ACTIVATE` (`kernel/src/arch/x86_64/syscall.rs:10138-10149`), then requires the focus to be
`receivable()` (`:10155-10157`). The WM's activator has neither path in.

**It cannot claim or forward.** `SYS_INPUT_POINTER_CLAIM` takes no handle at all and gates on
`caller_holds_input_system` (`kernel/src/arch/x86_64/syscall.rs:10279-10290`); `SYS_INPUT_POINTER_FORWARD` gates
the same way (`:10318-10329`). The activator's rights play no part, so a full ACTIVATE handle without the input
system routes nothing.

**Any other right on it.** The intersection above drops any right the source lacks; `SYS_DERIVE` requires the
child be a subset (`kernel/src/sched/process.rs:3603-3608`). If a caller asks for a semantic the source lacks,
the remaining handle has meta only and every input syscall refuses it on the semantic check
(`kernel/src/arch/x86_64/syscall.rs:9405-9408`). The probe's own `GRANT` sibling is the only broader handle, and
a copy granted onward is still ACTIVATE-only and still cannot activate without the input system
(`syscall.rs:10034`).

## 3. PASS — a forged or replayed click is refused

**No user-minted records.** Records are minted only by the kernel's HID flush: `mint_records`
(`kernel/src/atrium/focus.rs:588-631`), reached from `flush` when a pointer route is live
(`kernel/src/atrium/focus.rs:508-511`). The only userspace record operations are claim and forward, both gated
by `caller_holds_input_system` (`kernel/src/arch/x86_64/syscall.rs:10286`, `:10324`). There is no
pointer-inject syscall; the test-only `SYS_INPUT_FOCUS_TEST_INJECT` is key-only and not compiled in this feature
set (`kernel/src/arch/x86_64/syscall.rs:1524-1534`).

**Replay gets EALREADY.** `forward_record` first checks the route is the live pointer route
(`kernel/src/atrium/focus.rs:699-701`), then peeks and consumes the tag (`:706`, `:717`). A consumed tag is
`ConsumeError::Already` (`kernel/src/atrium/pointer_route_logic.rs:272-286`), mapped to `EALREADY`
(`kernel/src/arch/x86_64/syscall.rs:10349`). The WM's deliberate second forward is `-114`
(`userland/neo-worker/src/click_wm.rs:179-189`), and check 9 requires one press and one release
(`userland/script-closure-probe/src/script_click.rs:271-275`).

**One surface's record cannot be re-targeted by an untrusted process.** The target must be an activated client
route and not the pointer route (`kernel/src/atrium/focus.rs:707-715`); a reclaim resets the ring and bumps the
session generation (`kernel/src/atrium/focus.rs:644-659`), so a record from an earlier route session is
`NotRoute`/`Stale` (`:699-706`). The probe holds neither the route root (`pointer_route_rights` is `USE|RECEIVE`
with no `GRANT`, `kernel/src/sched/process.rs:362-366`) nor the input system, so it cannot forward at all.

*Boundary note (not a failure):* the kernel binds a record to the live **route** and the target to an
**activated client**; it does not carry a surface id, because a surface is not a kernel object. The trusted WM
chooses the target and the surface-local x/y. The property therefore holds against the untrusted (content)
process by the input-system gate, not by a kernel surface tag. The scenario has one surface, so a second-surface
leg is not present.

## 4. PASS — focus cannot be taken

**N1b: cannot receive before activation.** The probe creates its focus and requires `input::recv` to be
`PermissionDenied` before the grant (`userland/script-closure-probe/src/script_click.rs:192-201`). The kernel
returns `EPERM` when the focus is not `receivable()` (`kernel/src/arch/x86_64/syscall.rs:10155-10157`), and
`try_recv` re-checks `receivable()` before popping (`kernel/src/atrium/focus.rs:275-282`), where a client focus
is active only if `ACTIVE_INPUT_FOCUS` names it (`kernel/src/atrium/focus.rs:259-273`).

**Cannot self-activate.** `sys_input_focus_activate_impl` requires the input system first (`syscall.rs:10034`)
and an `ACTIVATE` handle second (`:10037-10041`). The probe has the second and not the first, so its own focus
cannot be made live; `mint_activator` creates the handle, not the authority.

**Cannot keep focus after the WM moves it.** Activation is one `ACTIVE_INPUT_FOCUS.swap` under `DELIVERY`
(`kernel/src/atrium/focus.rs:213-227`), and every receive re-checks `receivable()` (`:275-282`), so the old
client gets `EPERM` and does not pop the events already queued. `deactivate` is a compare-exchange that clears
the route only if that exact focus holds it (`:237-252`), so a stale client cannot clear the new focus.

*Note:* the probe can deactivate its own focus while it is active (it holds an ACTIVATE handle). That is
self-loss, not taking focus from another client, and after the WM moves the route it is `EAGAIN`.

## 5. PASS — the test roles reach no product image

**Kernel.** `neo-test-script-click-smoke` (`kernel/Cargo.toml:523-534`) is an ordinary test feature and pulls
`neo-test`. `test_harness` is compiled only with `neo-test` (`kernel/src/main.rs:125-126`), and the block is
`#[cfg(feature = "neo-test-script-click-smoke")]` (`kernel/src/test_harness.rs:3860`). The `product` set
(`kernel/Cargo.toml:157-168`) contains no `neo-test*`, and the shipped image kernel list is `desktop` +
`atrium-pointer-forward` + model/boot features (`tools/xtask/src/main.rs:8485-8500`), no test feature.

**Worker.** `script-click-wm` is opt-in (`default = []`, `userland/neo-worker/Cargo.toml:41`), the role is
feature-gated (`userland/neo-worker/src/main.rs:128`, `:449-452`), and xtask passes it only for
`script_click_smoke` (`tools/xtask/src/main.rs:3407`). The product image builds `desktop-with-model`, whose
worker feature is `desktop-lens` (`tools/xtask/src/main.rs:9839`), and the default build passes `None` → empty
worker features (`:9500`, `:9531`, `:9674`).

**Probe.** `script-click-probe` is a new bin (`userland/script-closure-probe/Cargo.toml:50-55`), staged only for
this scenario (`tools/xtask/src/main.rs:9192`) and built only when staged (`:10436-10443`); the product userland
build does not stage it.

*Residual:* #153 (N2) is the mechanical host test over the product and image-A feature closures and is not in
this branch. Here item 5 is true by construction; #153 will make it a test.

## 6. PASS — nothing weakened

`git diff --name-only 51c6cff4..e56787908` touches no `kernel/src/atrium/`, `kernel/src/arch/`,
`kernel/src/sched/`, `userland/neoplutarch-std-overlay/`, or `tools/ot61-pal-manifest.toml` file. The kernel
delta is `kernel/Cargo.toml` plus `kernel/src/test_harness.rs`; no syscall, right, route, or gate changed. The
probe uses only the existing `input::create` / `mint_activator` / `recv` and `channel::grant`
(`userland/script-closure-probe/src/script_click.rs:192-213`), so std gains no WM call and the platform manifest
is untouched.

The negative legs are present and fail the scenario if a gate opens: N1, no handles → both calls `EPERM`
(`userland/neo-worker/src/click_wm.rs:69-95`); N1b, own focus refuses input before activation
(`userland/script-closure-probe/src/script_click.rs:192-201`); N3, the replayed tag is `EALREADY`
(`userland/neo-worker/src/click_wm.rs:179-189`). xtask requires their order and the six WM lines
(`tools/xtask/src/main.rs:22486-22505`).

The full-tier green is the dispatch's run 47415585579; I did not re-run it. The S3a `rayon` line in
`Cargo.toml.head` is a build-correctness correction, not a security change.

## Verdict

**6/6 PASS; no security failure.** The input system is mint-only into the WM / session root and cannot be
granted, derived, or inherited; the content process gets only an attenuated ACTIVATE sibling over a channel; a
record can be forwarded only by the input-system holder and only for the live route; focus moves by an atomic
swap the client cannot perform; and the new test roles are opt-in features absent from the product closure.

Residual items for the PM, none blocking this read: #153's mechanical feature-closure test is not in this
branch; the cross-surface wording is enforced by the input-system gate rather than a kernel surface tag; and the
non-WM `forward` refusal is proven by the same gate as N1's two calls, not by its own scenario leg.
