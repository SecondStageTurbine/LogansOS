<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Feature gates inside syscall bodies, for the K1 and K0 scenarios

By Seat D, 2026-12-13, for the PM and Seat P (the per-scenario syscall check). The question: in the syscalls the
three K1 scenarios (`net_socket_lineage`, `_up`, `_off`) and K0's (`netdial_holders`, `_off`) use, which `cfg`s
inside a syscall body change what the call accepts, by handle kind or by argument? Two of these cost #235 a run
each:
- a syscall missing from the scenario's kernel (`SYS_HANDLE_INFO`, `SYS_SCHED_YIELD`, `SYS_TRY_RECV`);
- a `cfg` inside `SYS_CLOSE`'s body that left out `Handle::NetDial` (T9's code 25).

## Method

- **Scope:** K1 at `d5000293e`, before the T9 close fix (`787b1d2d0`), and K0 at `b7238e277`.
- **Syscalls:** each one the scenario programs call, taken from the libneo functions they use plus their raw
  `SYS_*` calls.
- **Bodies scanned:**
  - each syscall's dispatch arm, and the `*_impl` function the arm calls;
  - the helpers those bodies call in `syscall.rs` and `process.rs`: `tcp_socket_lookup`, `socket_lookup`,
    `closes_object`, `close_handle`, `derive_handle`, `derive_net_dial_cap`, `revoke_handle`, `complete_grant`,
    `install_cap`, and the grant paths.
- **Evaluation:** every `#[cfg(..)]` and `cfg!(..)` in them, evaluated against each scenario kernel's feature
  closure resolved from `kernel/Cargo.toml`.
- **Not scanned:** deeper callees (the TCP stack itself, IPC internals), and gates on struct fields.

## Gates that change what a call accepts (the list)

| Syscall | Where | Gate | K1 on / off | K0 on / off | Effect in these kernels |
|---|---|---|---|---|---|
| `SYS_CLOSE` | `sys_close_impl`, the `close_handle` predicate and its result arm | `net-dial-public-only` | off / off (fixed in `787b1d2d0`) | off / off | A `NetDial` can't be closed: `EBADF`. K1's T9 needs it. K0 doesn't close a dial cap. |
| `SYS_CLOSE` | `closes_object` | `close-object-handles` (+ `atrium-compositor-g1`) | off / off | off / off | A `Process`, `Buffer` or `InputFocus` handle can't be closed: `EBADF`. |
| `SYS_CLOSE` | the predicate | (no arm at all) | — | — | `TcpSocket` and `TcpListener` are never closable by `SYS_CLOSE`, in any kernel. The legs that `sys_close` a listener ignore the result, so those handles stay open until exit. Not a failure, but a leg that ever checks such a close will meet it. |
| `SYS_CLOSE` | slots 0 and 1 | `pipe`; `serial-stdin`/`usb-hid`; `net-dial-public-only` | off / off | off / off | Closing slot 1 (stdout) is `EBADF` unless it is a pipe end or, with `net-dial-public-only`, a `NetDial`. The K1 peer's root dial cap sits in slot 1 and is never closed. Note it for any future leg that does close it. |
| `SYS_SOCKET_SEND` (`sys_tcp_send`) | after the TCP lookup fails | `net-socket-lineage` (`cfg!`) and `net-dial-cap` | lineage on / off | n/a | K1 on: a closed or revoked TCP handle returns the lookup's error (`EBADF`). K1 off: it falls through to the `net-dial-cap` arm and returns **`ENOSYS`**, not `EBADF`. The off scenario's lines don't depend on it (its sockets survive). |
| `SYS_NET_LISTEN_TCP` | `sys_net_listen_tcp_impl` | `net-socket-lineage` | lineage / common | n/a | On: `LISTEN` required, listener installed as a child. Off: no `LISTEN` check, installed as a root. Intended (K1's subject). |
| `SYS_NET_DIAL` | `sys_net_dial_impl` | `net-dial-public-only` | off / off | n/a | Without it, non-public (loopback) targets dial without `NON_PUBLIC`. The scenarios dial loopback; with this feature on, every dial would need `NON_PUBLIC`. |
| `SYS_NET_DIAL` | install | `net-socket-lineage` | child / root | n/a | Intended (K1's subject). |
| `SYS_SPAWN` | inheritance | `cap-rooted-open` | old File rule / old | old / old | A `File` is inherited by the pre-`cap-rooted-open` rule. No leg passes a file. |
| `SYS_SPAWN` | inheritance | `installer`, `system-store`, `arthur-store`, `mount-authority`, `power-cap` | off | off | Those kinds' refusals are absent, and their handles don't exist in these kernels. No effect. |
| `SYS_SPAWN` | inheritance | `netdial-holders` | n/a | on / off | K0's holder check on a spawned `NetDial`. Intended (K0's subject). |
| `SYS_SPAWN` | budgets, stdio | `mem-quota`, `obj-quota`, `pipe` | off | off | The budget and stdio words are ignored. The scenarios pass none. |
| `SYS_GRANT`, `SYS_TRY_GRANT` | by-kind refusals | `installer`, `system-store`, `arthur-store`, `mount-authority`, `power-cap` | off | off | No effect (no such handles). |
| `complete_grant` | recipient check | `netdial-holders` | n/a | on / off | Intended (K0's subject). |
| `derive_handle` | `ArthurStore` refusal | `arthur-store` | off | off | No effect. |

Everything else the scan found is either a test seam that both scenario kernels compile, or a gate that doesn't
change acceptance (quota charges, logging).

## What the check could learn next

Seat P's check sees whether a syscall exists in a scenario kernel. The next class is **a call that exists but
refuses this handle kind in this kernel**. In this set there are four cases:
- `SYS_CLOSE` of a `NetDial` (fixed for K1);
- `SYS_CLOSE` of the object kinds;
- `SYS_CLOSE` of TCP sockets and listeners (never accepted);
- `SYS_SOCKET_SEND`'s `ENOSYS` fallback on a dead TCP handle.

A cheap form of the check:
- for each scenario, list the `(syscall, handle kind)` pairs its legs use whose result they check;
- require that the kernel's `cfg`s accept each pair.

That needs a small table from each scenario's author. Grepping can't recover it, because the handle kind of a
`sys_close(FileHandle(x))` is only known from the leg.
