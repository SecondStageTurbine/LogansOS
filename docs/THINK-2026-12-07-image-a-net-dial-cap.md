<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: closing image A's ambient network syscalls (`net-dial-cap` in the shipped kernel)

Status: design note, nothing built. By Seat D. This is the PM's first item in the networking lane (2026-12-07): scope
turning `net-dial-cap` on in image A, and say whether the ambient socket syscalls can simply be compiled out.

Source references are to `origin/main` @ `147b6fcc`.

**Short answer: yes, and it is a one-line feature change.**
- Adding `net-dial-cap` to `PRODUCT_IMAGE_KERNEL_FEATURES` compiles the ambient syscalls out of image A. Every network
  syscall then needs a capability that only `init` holds.
- Nothing that ships uses the network from user space, so nothing stops working.
- **The kernel gets smaller:** `.text` falls by 608 B (§5). The ambient code that goes is bigger than the capability
  path that comes in.

## 1. What image A's kernel does today

- **`PRODUCT_IMAGE_KERNEL_FEATURES`** (`tools/xtask/src/main.rs` 9455-9486) has no `net-dial-cap`.
- **So the capability-free network syscalls are compiled in, and any process can call them**
  (`kernel/src/arch/x86_64/syscall.rs` 1352-1400):
  - `SYS_SOCKET_CREATE`, `SYS_SOCKET_BIND`, `SYS_SOCKET_SENDTO` and `SYS_SOCKET_RECVFROM` (UDP);
  - `SYS_NET_CONNECT_TCP`;
  - `SYS_NET_LISTEN_TCP`, without a capability;
  - `SYS_NET_RESOLVE`;
  - the three-argument `SYS_NET_DIAL` (6125-6163).
- **Image A reaches a real network.** It has the `rtl8125` driver with `rtl8125-dma-without-iommu`. At boot the
  driver runs DHCP and ARP-resolves the gateway (`kernel/src/drivers/net/rtl8125.rs` 1215-1300, `boot_dhcp`). So on a
  machine with that NIC, those syscalls reach the LAN and, through the gateway, the internet. This isn't loopback only.

## 2. What ships that uses the network from user space

**Nothing.** Read from the code, every user-space caller of a network syscall is one of these:

| Caller | In image A? | Why not |
|---|---|---|
| neo-arthur `net_dial` (`neo-arthur/src/main.rs` 5047-5057) | Built, never dials | It needs a held Network grant. The code that receives one is compiled only with Arthur's `net-dial-cap` feature (5199-5216, 5254-5266), which image A's Arthur features don't include (`tools/xtask/src/main.rs` 11065-11084; `arthur-compositor-product-integration`, `neo-arthur/Cargo.toml` 60) |
| neo-shell's per-host scopes (`neo-shell/src/main.rs` 580) | Not reached | The shell gets a dial capability only through `shell_inherited_handles`, under neo-init's `net-dial-cap` feature (`neo-init/src/main.rs` 144-152), which image A doesn't build |
| neo-init's network legs (`main.rs` 812-860, 8647-8960) | No | Test features only |
| neo-worker's fixtures (2356-2400, 3040-3064) | No | Test features only |
| the fetch broker | No | Image A doesn't build it |

**Kernel-internal networking is not a syscall,** so the change doesn't touch it: the RTL8125's DHCP, the gateway ARP,
and the boot evidence lines all call the stack directly.

**Time sync, updates and the installer:**
- there is no network time sync: no NTP or SNTP client exists anywhere in the tree;
- there is no update client;
- the installer writes a local disk, and isn't in image A's kernel features (`installer` is absent).

## 3. Who would hold a dial capability in image A, and with what scope

| Holder | Scope | Why |
|---|---|---|
| `init` | The root: any host, any port, `USE|DERIVE|GRANT|REVOKE` + `DIAL` (+ `NON_PUBLIC` with `net-dial-public-only`). Minted by the kernel (`kernel/src/main.rs` 1190-1194, `process::root_net_dial_cap`) | `net-dial-cap` mints it into the session root. Init doesn't use it, and image A's init passes it to no one |
| everyone else | none | Nothing in image A's userland derives, grants or spawns with it (§2) |

So after the change, **no process except `init` has any network authority**:
- the ambient syscalls return `ENOSYS` (1399-1401);
- dial and listen need a `NetDial`, and only `init` holds one;
- the socket I/O syscalls need a socket handle, which only a dial or an accept makes.

Init is the session root and part of the trusted base, so its holding the root is the same trust it already has for
the system store, the mount authority and the power capability.

**An option, not recommended:** `net-dial-cap` without minting the root into init (a small new cfg). Image A would
then have no network authority anywhere in user space. It buys little (init is trusted), and it makes the first
networking slice re-add the mint. I'd keep the mint.

## 4. What else changes when the feature goes on

- **Init's handle slots shift by one.** The root `NetDial` is pushed first (`root_inherited_caps`, `kernel/src/main.rs`
  at the "[0] NetDial" comment), so every later root capability moves up a slot. Image A's code finds them by kind,
  not by slot:
  - the kernel's checks are `Process::holds_gpu_submit`, `holds_input_system`, `holds_system_store` and
    `holds_mount_authority` (`process.rs` 2421-2680), and `caller_holds_*`;
  - user space uses `libneo::root_dir_cap()` (a scan for `FLAG_ROOT_DIR`), the scan for `BrowserRuntime` in
    `spawn_browser`, and the scan for `ArthurStore`.
  - The one fixed slot in the shipped path, `sys_input_sak_op(OP_ENGAGE, Handle(0))` (`desktop_session/lock.rs`
    364), passes a handle the kernel ignores for that op (`sak_op` op 2, `syscall.rs` 10722-10745).

  **A boot is still the proof.** A reviewer should search for any other `Handle(n)` that names a root capability in
  the product path.
- **`SYS_NET_DIAL_CAP_DERIVE`** becomes live (today it returns `ENOSYS`). Only a `NetDial` holder can use it.
- **The ambient dial body is replaced by the capability body.** A three-argument call from an old binary would pass
  garbage as the capability index and get `EACCES`. No shipped binary calls it.

## 5. The kernel `.text` cost

Measured locally on `origin/main` @ `0c296051`, building image A's kernel the way xtask does: the 30 features of
`PRODUCT_IMAGE_KERNEL_FEATURES`, opt-level 3, one codegen unit, `-Zub-checks=no`.

| Build | `.text` (bytes) | Δ vs image A |
|---|---|---|
| image A as shipped | 1,612,293 | — |
| + `net-dial-cap` | 1,611,685 | **−608** |
| + `net-dial-cap` + `net-dial-public-only` | 1,616,997 | +4,704 |

The ceiling is 1,633,221 B (`tools/size-budget.toml`). CI measured image A at 1,600,453 B when it was set, and
main has grown since (this local build of `0c296051` is 1,612,293 B, 20,928 B under the ceiling).
- **`net-dial-cap` alone fits with room to spare:** it removes 608 B, and needs no ceiling change.
- **The other lane that is over the ceiling** is unaffected, or helped by the 608 B.

**Caveats:**
- These are local numbers. CI's runner may differ by a few hundred bytes, and the CI run on the PR is the measure of
  record.
- `net-dial-public-only` adds the public-address check after resolution. Image A dials nothing today, so it can wait
  for the first networking slice. The change I'd make now is `net-dial-cap` alone, unless the PM wants both at once.

## 6. The change, and its proof

**The change:**
1. `tools/xtask/src/main.rs`: add `"net-dial-cap"` to `PRODUCT_IMAGE_KERNEL_FEATURES`, with a comment saying why.
2. Add the same feature to `.github/workflows/ci.yml`'s `product-real-lm` clippy set, which mirrors image A.
3. Add it to `neo-test-product-integration`'s kernel features, with a new stage in its init. The stage calls each
   legacy syscall and requires `ENOSYS`; that is `legacy_egress_surface_closed()` from neo-init's `https_fetch_tests`,
   moved to a shared module, `legacy_egress`. It also requires init's slot 0 to be the root `NetDial`. xtask requires
   the stage line, `stage=network legacy_syscalls=enosys root_slot0=net_dial`.
   - **How slot 0 is tested** (#215's first full run, run 49069796945, failed here with code 302). The product
     kernel has no `SYS_HANDLE_INFO`: only `browser-runtime`, `cap-rooted-open` or `installer` compile it, and the
     scenario's feature set has none of them. The first version asked `sys_handle_info(0)`, got `ENOSYS`, and
     failed. Slot 0 is now tested by what only the root `NetDial` can do: derive two children of unrelated
     scope, `phase4.test:4433` and `root-probe.invalid:80`. A scope is an exact host or the root's `*`, and an exact
     port or the root's `0` (`net_dial_cap_logic::scope_allows`), so only a capability with the root's scope derives
     both; one narrowed to either refuses the other (relay 915 item 2a). The derive checks the handle's kind first
     (`EBADF` for any other). Each child is revoked again, and a revoke that fails fails the stage (code 4; relay
     915 item 2b). The same derive from slot 1 (the GpuSubmit) must answer `EBADF`, so the check tells the slots
     apart; if it succeeds, that child is revoked too, with the same check.
4. **The slot-shift leg:** add it to `neo-test-desktop-intro-boot`'s kernel features too. That is image A's session
   (the intro on `desktop-full`), so the gate boots the WM that ships, with its root caps one slot later. Every
   existing required line of that scenario then has to pass as it did. The intro's kernel stops being identical to
   `desktop_full_boot`'s, which is stated at the feature.
5. A host test (`tools/xtask`, beside 33553-33694) asserting `PRODUCT_IMAGE_KERNEL_FEATURES` contains
   `net-dial-cap`, so it can't be dropped silently.

**The size budget:** `net-dial-cap` alone shrinks `.text` (§5), so no ceiling change. If `net-dial-public-only` is
added later, its 4,704 B is that slice's to justify.

**What a reviewer checks:**
- §2's claim that nothing shipped calls a network syscall: a search of every user-space caller of `SYS_SOCKET_*`,
  `SYS_NET_*` and `libneo::sys_net_*` / `sys_socket_*` / `sys_tcp_*`, against image A's userland features.
- §4's slot shift: no product-path code names a root capability by slot.
- The product-integration scenario boots with the feature, and its legacy-syscall leg passes.
- The size-budget result, and the reason if the ceiling moves.
- Nothing weakened: no test, budget or guard relaxed except a ceiling raise with its stated reason.

**Kill-switch:** the feature itself. Removing it from the list restores today's kernel exactly; `net-dial-cap`'s own
kill-switch scenario (`net_dial_cap_kill_switch`) already pins that equality.

**I-14:** no driver change, and the kernel's own DHCP and ARP are untouched.

**Gate:** the change touches `tools/xtask/` and `.github/workflows/`, so it is `full-alone` by `gate-plan`.

## 7. For J.c.

Nothing here needs a decision from him beyond what the PM has passed on. One fact makes the gap concrete: image A on
an RTL8125 machine takes a DHCP lease at boot, so the ambient syscalls reach the real network, not only loopback. No
shipped code uses them, and this change closes them.
