<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 N2, the browser app loads a page through its own fetch broker

Status: design note, revision 3. Nothing is built yet. By Seat D.

**Revision history.**
- **r1** (`01d90f9b`, plus §4a at `fea25fbe`) was read by relay 757 (Atlas,
  `Plans/RETURN-2026-12-07-ot61-n2-design-atlas.md`). Verdict: FAIL, revise before building.
- **r2** (`8959b287`) answers each of that read's six items in its own section.
- **r3** (this one) adds K0, which the PM asked for: by-kind rules for `NetDial` on every path that moves a handle, and
  a kernel table of who may hold one. K0 also settles D2, so r2's recommendation (A1, a grant over a bootstrap channel)
  is withdrawn: K0 refuses that grant.

The PM's D1-D4 choices stand:
  - one broker per browser, spawned by the WM;
  - a dial capability derived by the WM;
  - a fixed test URL;
  - the WM starts the test fixture.

  What changes is how those choices are carried out.

**N2 is a bigger slice than r1 scoped. It needs three kernel changes first:**
- **K0** (§3.0): `NetDial` gets by-kind rules on every path that moves a handle. The kernel keeps a table of which
  module may receive one, by which path, and whether its copy keeps `GRANT`. A broker's copy never does. This is how
  the broker comes to hold its dial capability (D2).
- **K1** (§3.2): a socket from `SYS_NET_DIAL` is a derived child of the dial capability that made it. It carries
  `GRANT` only if that capability does.
- **K2** (§4.1): a new syscall, `SYS_CAP_TIE`. It revokes a capability when a named process ends.

Each is its own kernel change with its own review (§5).

The note builds on the r3 stack, as these branches:
- S3b: `backup/ot61-s3b-click-r3`;
- S4a: `backup/ot61-s4a-window-r3`;
- S4b: `backup/ot61-s4b-click-r3` @ `e106f191`;
- N1: `backup/ot61-n1-fetch-r3` @ `b9db5e5d`. Atlas read `fc6a8e18`; the two have the same tree, and only the commit
  message differs.

Source references are to that N1 tip. Paths written `neo-init/...` mean `userland/neo-init/...`.

## 1. What N2 has to show

S4a/S4b's browser app renders a bundled `about:srcdoc` page in its window. N1 proved, in a probe, that Servo's script
loads an `https://` page through the fetch broker, while the content process holds no dial capability. N2 joins the two:
- the real WM launches the browser app;
- the app's page comes over HTTPS through a fetch broker that belongs to that browser;
- the frame is checked on screen.

**The boundary N2 claims, stated exactly:**
- The browser's only path to the network is its broker.
- Its only other peer is the WM, which carries no network traffic (Atlas item 3: PASS).
- The broker's network reach is bounded by the kernel scope of its dial capability (§3.3), whatever its code does.
- That reach ends when the browser ends (§4).

## 2. What the code says (read, not assumed)

- **The WM spawns the browser** in `spawn_browser` (`neo-init/src/desktop_session.rs` 5074-5119).
  - It passes two handles: the session channel's client end, and a `BrowserRuntime` derived to `USE|GRANT` +
    `THREAD_SPAWN`.
  - The spawn is budgeted: 512 MiB with `browser-script`.
- **Spawn needs GRANT.** Spawn inheritance (`kernel/src/arch/x86_64/syscall.rs` 2140-2205) installs a non-file handle in
  the child only if the parent's copy carries `GRANT` (2191, `EPERM` otherwise).
  - The child's copy gets the parent's rights unchanged, `GRANT` included.
  - The child's copy is a derived child of the parent's copy, so the parent can revoke it.
  - The `BrowserRuntime` comment at 5063-5072 records this constraint.
- **Grant can drop GRANT.** Every grant path ends in `complete_grant` (`kernel/src/sched/process.rs` 4204-4290). It
  installs in the recipient a child of the source with rights = source ∩ offered ∩ the recipient's `max_rights`, under
  `CAP_GRAPH` from the source lookup to the install (CP-87).
  - The source needs `GRANT`; the child needs nothing.
  - So a capability with `GRANT` in the WM can be granted to the broker without `GRANT`, in one step, with the WM's
    copy staying its revocation parent.
  - A grant completes only if the recipient is parked in `SYS_RECV_GRANT`, or calls `SYS_TRY_RECV_GRANT`. A process
    never receives a capability it didn't ask for.
- **Init's dial capability.**
  - On a `net-dial-cap` kernel the session root (init, which runs the WM) receives the root `NetDial`
    (`kernel/src/main.rs` 1190-1194).
  - Image A's kernel has no `net-dial-cap` (`PRODUCT_IMAGE_KERNEL_FEATURES`, `tools/xtask/src/main.rs` 9061-9178).
- **Without `net-dial-cap`, the legacy network syscalls are ambient.**
  - `SYS_SOCKET_CREATE`, `SYS_NET_CONNECT_TCP`, `SYS_NET_RESOLVE` and the rest are compiled in only without
    `net-dial-cap` (`syscall.rs` 1352-1400).
  - So on image A's kernel any process, the S4a browser included, can open a socket without a capability. N2 doesn't
    change image A. §8 records this as a fact that N3, the product shape, must settle.
- **Network objects.**
  - On a `net-dial-cap` kernel, a process gets network objects only three ways:
    - `SYS_NET_DIAL`, with a `NetDial` capability (6165-6265);
    - `SYS_NET_LISTEN_TCP`, which needs a `NetDial` capability with the root host pattern and root port (5957-5976);
    - `SYS_NET_ACCEPT_TCP` on a listener it holds.
  - Each mints the object with full rights, `GRANT` included (`process.rs` 290-325).
  - Dial installs its socket as a new lineage root (6249-6258). Revoking the dial capability therefore leaves the
    socket alive, which is by design today.
- **The broker** (`userland/fetch-broker`) takes handle 0 = its channel to one content process, and handle 1 = a dial
  capability.
  - Today it assumes that capability carries `GRANT`, derives a GRANT-less request root from it, and closes it
    (`main.rs` 112-141). Between start and that close it holds a delegable dial capability: the window the PM rejects.
  - It checks for channel closure only at the top of its receive loop (66-76).
  - A dial that returns `EAGAIN` is retried with no bound (206-220).
  - Its sends block (86-89).
  - TLS has a 10 s no-progress timeout per wait (`tls.rs` 26-58).
- **N1's shim** (`script-closure-probe/src/fetch_shim.rs`):
  - its fetch send blocks (130-140);
  - its receive loop has no per-turn budget (362-385);
  - a closed channel is its only failure signal (`broker_gone`).
- **The browser's desktop handshake** (`browser_script.rs` 233-330):
  - it sends `CREATE_SURFACE` on the session channel;
  - it receives a surface channel;
  - it grants the WM a buffer and an activator.

  So after the handshake the browser holds three channels, not two.
- **N1's page makes three fetches** (`fetch_logic.rs` 64-95):
  - the document (a 302, followed by the broker);
  - `/a.css`;
  - the script's `http://phase4.test:4433/refused`, which the broker refuses by policy.

## 3. Authority (Atlas item 1)

### 3.0 K0: who may hold a `NetDial`, enforced by kind

**Why.** A capability that reaches the network is at least as sensitive as the installer, the system store and
ArthurStore, which the kernel already refuses by kind. Today a `NetDial` moves on the rights rule alone (§3.2).

**Who holds one today.** Read from the N1 tip:

| Holder (module) | How it gets the capability | From | Its copy keeps `GRANT`? | Why |
|---|---|---|---|---|
| `init` (neo-init, which runs the WM) | Kernel mint at spawn (`kernel/src/main.rs` 1190-1194) | — | Yes | The root. It is the only process that moves dial capabilities to modules other than Arthur |
| `shell` | Spawn inheritance (`neo-init/src/main.rs` 144-146, `shell_inherited_handles`) | `init` | Yes | It derives per-host scopes (`neo-shell/src/main.rs` 580) and grants them to Arthur (`grant_arthur_caps`), so it needs `GRANT` |
| `arthur` | `SYS_GRANT`; Arthur receives with `max_rights = USE|REVOKE + DIAL` (`neo-arthur/src/main.rs` 5201-5207) | `shell` | No | Arthur's approved network grants |
| `fetch-broker` | Spawn inheritance (`neo-init` `fetch_broker_tests`, 8681; the kernel harness) | `init` | No (today it gets `GRANT` and drops it: A4) | Serves one content process |
| `worker`, as the HTTPS fixture | Spawn inheritance (`fetch_broker_tests`, 8663; N1's harness) | `init` | No | Test-only |

**K0's rule.**
1. **A kernel table.** It lives in a host-testable logic module, `net_dial_holders`, beside `net_dial_cap_logic`. Each
   row gives: recipient module, path (spawn or grant), the donor module, and whether `GRANT` survives. The rows are
   the five above. The fixture row is compiled only under `neo-test`.
2. **Every path that moves a `NetDial` consults the table:**
   - spawn inheritance (`sys_spawn_impl`, keyed on the spawned module's name, as `installer_inheritable_by` is);
   - `SYS_GRANT` and `SYS_TRY_GRANT`, donor side: the donor must be a module the table lets move one (`init`, `shell`);
   - `complete_grant`, recipient side, keyed on the recipient's `Process::name`.

   A move that no row allows returns `EPERM`, before any other check, as the existing by-kind arms do. Moves of a
   `NetDial` keep the general rule too: the source needs `GRANT`.
3. **The kernel installs the recipient's copy with `GRANT` removed** unless its row keeps it. That happens inside the
   same install (`complete_grant`, or the spawn's `with_cap`), so there is no moment in which a broker holds `GRANT`.
   The donor's copy stays the parent, so the donor can revoke it.
4. **Who the names are.** A module name is the name of a module the kernel ships; a process can't choose its own. So
   "the recipient is `fetch-broker`" means the kernel's own `fetch-broker` binary. The weakness of a name rule is that
   any process allowed to spawn `fetch-broker` gets a dial-capable process. The rule therefore also requires the
   donor to be `init` for that row.

**What K0 gives D2.** The WM (init) spawns the broker with `[A, D0]`, as r1 wanted. The kernel installs a GRANT-less
child of `D0` in the broker, and the WM keeps `D0`. This is no longer the spawn-needs-GRANT problem Atlas found: `D0`
carries `GRANT` in the WM, and only the broker's copy is stripped, by the table, not by the broker.

**K0's guards.**
- **Host:**
  - a test pins the table to the five rows above. A new holder means changing that test, in review;
  - a test checks that the fixture row is under `neo-test`, and the existing `product_features_tests` proves no
    product kernel reaches `neo-test`.
- **Kernel scenario,** `neo-test-net-dial-holders`, one leg per path:
  - spawn inheritance to a module not in the table (`worker` without the test row's feature, and `browser`) is
    refused;
  - spawn to `fetch-broker` installs without `GRANT`, and the parent's revoke reaches the copy;
  - `SYS_GRANT` and `SYS_TRY_GRANT` from `init` to the browser are refused;
  - a grant from `shell` to Arthur is allowed, without `GRANT`;
  - a grant from Arthur to anyone is refused (Arthur has no `GRANT`, and isn't a donor in the table);
  - `complete_grant`'s recipient check is reached through a test seam with the donor check bypassed, as the
    ArthurStore defence-in-depth arm is.
- **Kill-switch.** Feature `net-dial-holders` (implies `net-dial-cap`). Off is today's rights-only behaviour. A control
  leg runs the same probes with it off, and shows the browser grant succeeding.

**The by-kind asymmetry Atlas found** (`SYS_GRANT` refuses `MountAuthority` and `PowerControl`; `SYS_TRY_GRANT` and
`complete_grant` don't) is not part of K0. K0 is about `NetDial`. I recommend it as its own small fix, with a test per
kind per path, so the two reviews stay separate.

**The review.** K0 changes the spawn and grant paths, and touches no teardown or scheduler code. Contained kernel code:
GPT-6-Luna, high. It is security-relevant and Claude-authored, so a Muse read applies too, per the standing rule.

### 3.1 How the broker gets its dial capability: options

| Option | What it is | Kernel change | Cost |
|---|---|---|---|
| **K0, a kernel rule keyed to who the recipient is** (recommended) | §3.0. Spawn inheritance of a `NetDial` to `fetch-broker`, from `init`, installs it without `GRANT` | Part of K0 | K0's own review. It needs no extra handles, and no wait at launch |
| A1. Grant over a bootstrap channel (r2's recommendation) | The WM grants `D0` over a channel; `complete_grant` installs a GRANT-less child | None today; **refused under K0**, which allows no grant to `fetch-broker` | A bootstrap channel and a bounded WM wait. Withdrawn: K0 settles D2 more simply, and in the kernel |
| A2. A spawn variant with a per-handle rights mask | `sys_spawn_*` takes, for each inherited handle, the rights to install | A spawn ABI change | Touches every spawn variant, for one capability kind |
| A4. GRANT at spawn, dropped by the child | Today's broker | None | A live delegation window. Rejected by the PM |
| A5. Keep GRANT (the `BrowserRuntime` precedent) | Arguing the broker has no peer to pass it to | None | False: the broker's job is talking to a peer. See §3.1.2 |

#### 3.1.1 What changes in the broker

- **Its handles.** Handle 0 is the content channel. Handle 1 is a `NetDial` installed without `GRANT`: by K0 on the
  WM's spawn path, and by N1's kernel harness, which builds handles directly and changes to install it without
  `GRANT`.
- **The derive-and-close goes** (`request_root`, `main.rs` 112-141). The broker derives each request's scope from
  handle 1. N1's window closes too.
- **It refuses a `NetDial` that carries `GRANT`.** It exits with code 3, and the line says so. Under K0 that can't
  happen; the check is a belt.
- **Its self-check line** reports `GRANT` absent, from `sys_handle_info`, before any request. The scenario requires the
  line.

#### 3.1.2 A finding on the same rule: the browser's runtime capability

S4a's argument for giving the browser `BrowserRuntime` with GRANT was that the browser has no peer but the WM. That was
already loose: the surface channel is a second WM channel. N2 makes it false, because the broker is a non-WM peer: the
browser could grant its runtime capability (`THREAD_SPAWN`) to the broker. That is thread authority under the broker's
own budget, not network or governance authority. Even so, the argument is wrong, and N2 is what breaks it.

**Recommendation: under `browser-net`, deliver the runtime by grant, without `GRANT`.** K0 doesn't cover
`BrowserRuntime`, so this uses the existing grant path:
- The browser's handles become: session channel, broker channel, bootstrap channel.
- The browser takes `USE + THREAD_SPAWN`, without GRANT, by `SYS_RECV_GRANT` on the bootstrap channel before it starts
  any thread, then closes that channel.
- With `browser-net` off, S4b's spawn is unchanged (§6).

### 3.2 What else could carry network authority, and K1

With the dial capability GRANT-less, these paths remain. Each is listed with what stops it.

| Carrier | Today | N2 |
|---|---|---|
| **A dialled `TcpSocket`.** Full rights, GRANT included (`process.rs` 315-319). Accepted by `SYS_GRANT`, `SYS_TRY_GRANT` and spawn inheritance. A new lineage root, so revoking the dial capability leaves it alive (Atlas's sequence) | Delegable, and survives revoke | **K1** (below) |
| An accepted `TcpSocket` or a `TcpListener` | Listening needs a root-pattern capability (5957-5976) | The broker's N2 scope is `phase4.test:4433` (§3.3), not the root pattern, so it can't listen and never holds either. The fixture holds them; it is test-only (§6) |
| Bytes relayed by the broker | The broker is a proxy by design. Its reach is its kernel scope (§3.3) plus its URL policy | Bounded by §3.3, for a compromised broker too. A compromised broker can relay anything inside that scope; no design stops that, so the scope is the bound |
| A child the broker spawns | The broker's channel ends carry GRANT, so a child could inherit them. Its dial capability has no GRANT, so a child can't inherit that | With K1, no socket can be inherited either. A child then has no network object. K2 (§4) revokes nothing in a child, because there is nothing there to revoke |
| A grant the content process didn't ask for | Grant requires the recipient to park in `SYS_RECV_GRANT` (§2) | The browser receives grants only in its desktop handshake and its runtime bootstrap, both from the WM. §3.5's check covers what it holds after them |

**K1: a dialled socket is a child of its dial capability, delegable only if that capability is.** This is a kernel
change under the feature `net-dial-socket-lineage`, which the N2 scenario kernel turns on.
- `sys_net_dial_impl` installs the socket as a derived child of `cap_h`'s cap id, with
  `full_tcp_socket_rights() ∩ (GRANT if the dial capability has GRANT)`.
- **Effects:**
  - the broker's sockets have no GRANT, so all three transfer paths refuse them by the rights rule;
  - revoking the broker's request scope, or any ancestor of it, revokes its sockets.
- **What it reverses.** It reverses the comment at 6255-6257 ("revocation does not cascade to live sockets by
  design"). That comment explicitly left the door open ("see OT-61 if cascade-on-revoke is later required"), and N2 is
  that case.
- **Effect on other users.** Every current dial-cap user (the broker, the `fetch_broker` and `fetch_page_smoke`
  scenarios, `phase4_https_fetch`'s holders) is affected. Before building K1, check how the broker's `Conn::close` is
  ordered: it revokes its scope, so with K1 that closes the socket. The order must be close the TLS session, then the
  socket, then revoke. Any other order would close the socket under the TLS session.
- **Kill-switch.** With the feature off, today's root sockets with full rights, unchanged.
- **K1's tests** (a kernel scenario, `neo-test-net-socket-lineage`):
  - a broker-shaped probe dials with a GRANT-less capability;
  - then it tries `SYS_GRANT`, `SYS_TRY_GRANT` and spawn inheritance of the socket: each returns `EPERM`;
  - then it revokes the dial capability, and a read on the socket returns `EBADF`;
  - the control leg, the same with the feature off, shows all three transfers succeeding.

**By-kind refusals.** `NetDial` gets them in K0 (§3.0). The asymmetry Atlas found for `MountAuthority` and
`PowerControl` is a separate fix (§3.0, last paragraph). The browser's containment against sockets rests on K1, which
every path checks through the rights rule, `complete_grant` included.

### 3.3 The kernel scope, and the fixture exception

- **The scenario kernel needs `net-dial-public-only`.** `net-dial-cap` alone doesn't refuse a DNS name that resolves to
  a non-public address (6219-6248). So `desktop_browser_net_boot`'s kernel feature, `neo-test-desktop-browser-net`,
  turns on `net-dial-public-only` (which implies `net-dial-cap`), K1's feature and K2's (§4). N1's scenario does the
  same (`kernel/Cargo.toml` 595-600).
- **The broker's scope is narrowed by the kernel, not only by its policy.**
  - In N2 the WM derives `D0` from init's root with `SYS_NET_DIAL_CAP_DERIVE(root, "phase4.test", 4433)`, then
    `sys_derive` to `USE|DERIVE|REVOKE|GRANT + DIAL|NON_PUBLIC`.
  - The broker's copy is the same, without GRANT.
  - So a compromised broker can dial `phase4.test:4433` and nothing else, and it can't listen (§3.2).
  - The broker's URL policy (HTTPS, bad ports, literal addresses, each redirect: `fetch-proto/src/policy.rs`) is a
    second, narrower layer. The kernel scope is the bound.
- **The fixture exception is stated, in two places, both test-only:**
  - **`NON_PUBLIC` on `D0`.** `phase4.test` resolves to the in-guest fixture, a non-public address. The WM adds
    `NON_PUBLIC` only under `browser-net-fixture`.
  - **The broker's `fixture-loopback`** keeps `NON_PUBLIC` on its per-request leaf for `phase4.test` alone
    (`fetch-broker/src/main.rs` 429-436). Without it the leaf drops `NON_PUBLIC`, as rung 5b requires.

  Both are guarded in §6.
- **N3's product scope is a wildcard host and port, which is the root pattern, so a broker holding it could listen.**
  N3 must either keep a non-root port pattern or split a `LISTEN` right from `DIAL` in the kernel. Recorded in §8, not
  decided here.

### 3.4 The browser's peers: the WM exception, stated

The rule is not "the browser holds no channel but its broker's". The rule is:

> The browser's network path is its broker channel only. Its other channels go to the WM, which has no code that
> forwards a client's bytes to the network.

Atlas item 3 checked that WM property and passed it. The desktop protocol is unchanged: the session channel, the
surface channel it receives, and the buffer and activator it grants.

The broker channel is identified by **slot**, not by being "the only other channel". With `browser-net` the browser's
handles at spawn are:
- slot 0: session channel (WM);
- slot 1: broker channel;
- slot 2: bootstrap channel (WM), closed after §3.1.2's runtime grant.

### 3.5 The browser's handle-table check

The app enumerates its handle table (`sys_handle_info` over 0..256) three times:
- after the runtime grant;
- after the desktop handshake;
- after the page has loaded.

The table must match exactly. After the handshake that is:
- three channels: slots 0 and 1, and the surface channel;
- one `BrowserRuntime`;
- the buffer and activator kinds the handshake leaves;
- nothing else.

Any `NetDial`, `Socket`, `TcpSocket`, `TcpListener`, or any kind not on the list, makes the app exit with code 71 and
a line naming the slot and kind. The scenario requires each `ok` line.

"Later grants" are covered, because the app calls `SYS_RECV_GRANT` only in those two WM exchanges (§3.2). The third
check proves that nothing arrived during the load.

## 4. Lifetime (Atlas item 2)

### 4.1 The requirement, and K2

**The requirement.** No broker holds a live dial capability or a live socket at any moment after its browser has
started to end. "Started to end" means its exit, a fault, a kill from outside, the WM's kill, the session's end, or the
WM's own death. Ordering logs after the fact don't prove this (Atlas): the WM sees a death only on its next turn, and in
that window the broker can still dial.

**Options:**

| Option | What it is | Kernel change | Cost |
|---|---|---|---|
| L1. The WM polls and revokes | The WM reaps with `WNOHANG` each turn. When it sees the browser's exit, it revokes `D0` and kills the broker | None | A window as long as one WM turn plus scheduling, during which the broker keeps the capability. Its reach in that window is §3.3's scope. That bounds the harm, but doesn't meet the requirement |
| **L2. `SYS_CAP_TIE`: the kernel revokes a capability when a process ends** (recommended, **K2**) | `SYS_CAP_TIE(cap_h, process_h)`: when `process` is torn down, for any reason, the kernel revokes `cap` and every descendant. That happens inside the teardown, under `CAP_GRAPH`, before the exit status can be waited on | **A new syscall.** It also adds a step to process teardown (the cap graph, CP-87/88/91), so it is concurrency-core | Its own THINK, a `full-alone` gate, and a cross-family SMP review |
| L3. A linked exit: the kernel kills the broker when the browser ends | A spawn option, or a syscall, that links two processes' lifetimes | A new syscall and a new cross-process kill path in teardown | Bigger than L2. A kill of a thread running on another CPU completes only at that thread's next kernel entry, so on its own it's no closer to zero than L2. L2 with K1 removes the authority, which is what matters, and the process can then end on its own |

**Recommendation: L2 (K2), with K1.** When the browser's teardown revokes `D0`, the revoke reaches:
- the broker's capability;
- its request scopes;
- through K1, its open sockets.

That all happens before anything can observe that the browser has gone. What remains is a broker process with no
network object, which exits when its `recv` fails, or is killed by the WM's bounded reap.

**K2's semantics** (to be settled in its own THINK):
- **Rights.** `cap_h` needs `REVOKE`. `process_h` needs `KILL`: authority over the process's life is what justifies
  tying something to it.
- **One tie per capability.** A tie isn't inherited or granted with the capability.
- **When the capability's own holder drops it** (a close, or the holder's teardown), its descendants are revoked, not
  re-parented. That covers the WM ending or closing `D0`: Atlas's point that closing an ancestor re-parents its
  descendants instead of revoking them (`process.rs` 3514-3539).
- **Tying to a process that has already exited** revokes at once and returns `ESRCH`. A browser that dies between its
  spawn and the tie therefore leaves no window.
- **Kill-switch.** With the feature `cap-exit-tie` off, the syscall returns `ENOSYS`, and teardown is unchanged.
- **Discriminators:**
  - a kernel scenario ties a capability to a child, kills the child from a third process, and requires the kernel's
    `cap tie revoked` line before the child's exit is waitable (the waiter's line must come after it);
  - the control leg, with the feature off, shows the descendant surviving.

**A finding for the record.** Without K2, nothing in the kernel ties two processes' authority together. Both the
browser and the broker are children of the WM, and the browser's exit-group cleanup (`process.rs` 5840-5867) covers
only its own threads.

### 4.2 `spawn_browser` with `browser-net`, step by step, and its unwind

Every step runs inside the WM's launch handling. The one wait (the runtime grant, step 6) is bounded inline (2 s), as
Link's handshake already is.
Reaps never block: they use the existing `WNOHANG` `dying` list (5923-5948), never `sys_wait(_, 0)`.

| Step | Action | If it fails |
|---|---|---|
| 1 | Find init's root `NetDial` | Launch fails (`DESKTOP apps browser broker step=root errno=`). Nothing to undo |
| 2 | Derive `D0` (§3.3) | Close whatever handle the derive produced. Launch fails (`step=derive`) |
| 3 | Create the broker channel (A, B) | Revoke `D0`, then close it. Launch fails |
| 4 | Spawn the broker with `[A, D0]`. K0 installs a GRANT-less child of `D0`. Close the WM's copy of A, and keep `D0` | Close A and B. Revoke `D0`, then close it. Launch fails (`step=broker-spawn`) |
| 5 | Create the browser's bootstrap channel (P2, Q2). Spawn the browser with `[session_client, B, Q2]`, budgeted. Close the WM's copies of B and Q2 | Revoke `D0`. Kill the broker, which puts it on the `dying` list. Close B, P2, Q2. Launch fails (`step=browser-spawn`) |
| 6 | `SYS_CAP_TIE(D0, browser)` | Kill the browser and the broker, both onto `dying`. Revoke `D0`. Launch fails (`step=tie`) |
| 7 | Grant the runtime over P2 (§3.1.2), retried with `SYS_TRY_GRANT` until 2 s. Close P2 | As step 6 |
| 8 | The desktop handshake, as today | As today: the browser goes onto `dying`. Its exit fires the tie |

**Two properties of the unwind:**
- **Revoke comes first on every failure path after step 2.** A failed revoke is logged. The broker is then killed anyway: a kill
  drains its handle table, which removes every dial capability and socket in it, whatever the revoke did. The kill is
  the backstop, and the revoke is what makes the window zero.
- **After step 5 the WM holds no end of the broker channel.** The broker's `recv` therefore fails exactly when the
  browser's last copy of B goes, at the browser's teardown. That replaces r1's "the WM keeps copies", and makes §3.4's
  claim (the WM has no read path to the broker channel) true by construction.

### 4.3 Every way a browser ends

The WM records the broker with its browser: the client record gains `broker: Option<BrokerLink { process, dial: D0 }>`.

| End | What happens |
|---|---|
| The browser exits, faults, or is killed from outside | Its teardown fires the tie (K2): `D0` and every descendant are revoked, sockets included (K1), before the exit can be waited on. The broker's `recv` on A fails, and it exits. The WM's next `WNOHANG` reaps the browser. That puts the broker on `dying`, with a kill after `EXIT_NS` |
| The WM ends the browser (its own decision) | As today: the session channel closes and the browser goes onto `dying`. Then as above |
| The session ends (`end_all`, 6000-6042) | Each browser goes onto `dying`, as today. `end_all` adds each broker too, so its bounded loop reaps and kills both. Brokers left unreaped after it are logged by name. Their authority is already gone: the browsers' teardowns, or the kill, removed it |
| The WM (init) dies | `D0` is dropped with the WM's table. K2's drop rule revokes its descendants |
| Partial launch | §4.2's table |

### 4.4 The broker's own bounds

These matter even with K2, because a stuck broker blocks only its own browser, but it still has to end:
- **Dial `EAGAIN`.** It is retried with `sys_sched_yield`, until the per-request deadline.
- **Per-request deadline.** 30 s end to end, covering DNS, connect, TLS and body. Past it the broker sends `ERROR
  Timeout`, revokes its scope and closes the connection.
- **Sends to content.** They use `try_send` with the same deadline. If content stops receiving for 10 s, the broker
  logs and exits.

## 5. Gate shape, and what N2 now consists of

| Slice | What | Gate |
|---|---|---|
| **N2-K0** | `net-dial-holders` (§3.0): the holder table, the four paths, its scenario, host guard and control | Kernel, full tier. Cross-family review (contained kernel code: GPT-6-Luna, high), plus Muse (security, Claude-authored) |
| **N2-K1** | `net-dial-socket-lineage` (§3.2), its scenario and control | Kernel, full tier. Cross-family review (contained kernel code: GPT-6-Luna, high) |
| **N2-K2** | `SYS_CAP_TIE` (§4.1): its own THINK first, then the build, its scenario and control | `full-alone`, because it touches process teardown and the cap graph. Cross-family SMP review (GPT-6.1-Sol, high). Pitfall bank (§9) |
| **N2** | The WM, broker, browser, fixture and scenario changes in this note | Userland plus the kernel harness's DNS block for N2's scenario. The tier is whatever `gate-plan` says |

N2 depends on all three kernel slices, and on the product-features guard (§6). The `MountAuthority`/`PowerControl`
by-kind asymmetry (§3.0) is a separate kernel item for the PM to place.

## 6. Test-only parts and the kill-switch: the contract (Atlas item 4)

### 6.1 The feature graph

| Crate | Feature | Implies | What it does |
|---|---|---|---|
| neo-init | `browser-net` | `browser-script` | Spawns the broker with each browser (§4.2) |
| neo-init | `browser-net-fixture` | `browser-net` | Starts the fixture at session start (§6.3); fixes the URL; adds `NON_PUBLIC` to `D0` |
| browser binary (script-closure-probe's `browser` bin) | `browser-net` | — | Attaches the shim; loads the URL it is given; makes the §3.5 checks; takes the runtime by grant |
| fetch-broker | `fixture-loopback` (existing) | — | Keeps `NON_PUBLIC` for `phase4.test` |
| neo-worker | `fetch-pages-fixture` (N1) | — | The HTTPS fixture role; with N2 it takes its listen capability by grant (§6.3) |
| kernel | `neo-test-desktop-browser-net` | `neo-test`, `net-dial-public-only`, `net-dial-holders`, `net-dial-socket-lineage`, `cap-exit-tie`, and the desktop scenario's existing features | The scenario. Its own block in `test_harness.rs` injects DNS for `phase4.test`, gated on this feature alone, not on a general desktop or net-dial feature |

**Rules on the graph.**
- **`browser-net` without `browser-net-fixture` is a `compile_error!` in N2.** It needs a URL source, and in N2 the only
  one is the fixture; N3's is Arthur's intent. So the configuration Atlas names, fixture on with net off, can't be
  built, because the fixture implies net. Net on with the fixture off can't be built either, until N3 gives it a
  meaning.
- **xtask stages the cross-crate features together.** The browser binary gets `browser-net`, and the broker
  `fixture-loopback`, exactly when neo-init has `browser-net-fixture`. One xtask table maps neo-init's feature to the
  others. A host test checks that the table and the scenario's feature lists agree.

### 6.2 Guards, each with a check that must fail

| Test-only part | Guard | Its failing check |
|---|---|---|
| `browser-net-fixture` (neo-init) | (1) The product-userland-features guard (`backup/product-userland-feature-guard` @ `dd7f4958`, `product_userland_features_tests.rs` 84-93), which classifies `*-fixture` as test-only. **It isn't on the N1 stack: it is an integration prerequisite. N2 lands after it, and N2's own PR runs it in Host Tests** (`cargo test -p xtask product_userland_features`). (2) A `compile_error!` against `product-integration` in neo-init, like the `lock-switch-test` belt | A host test case that adds a synthetic edge (a product build's feature list enabling `browser-net-fixture`, directly and through a feature that implies it) must fail the guard. On the N1 stack alone, nothing fails it. That is why the guard is a prerequisite |
| `fixture-loopback` (fetch-broker) | The same guard (`TEST_ONLY_BY_NAME`). Image A doesn't build the broker | The same synthetic-edge case, for the broker |
| `fetch-pages-fixture` (neo-worker) | The same guard (`*-fixture`) | The same |
| The DNS injection | Its own `neo-test-desktop-browser-net` block. `test_harness` compiles only with `neo-test`, and `product_features_tests` proves no product kernel reaches `neo-test*` | The existing `product_features_tests` check, plus a host test that the block's feature gate is the scenario's own feature |

### 6.3 The fixture's start (`browser-net-fixture`)

At session start, before Home is ready:
1. The WM derives the fixture's capability: root pattern, `USE|DIAL|NON_PUBLIC`, with GRANT on the WM's copy.
2. It spawns neo-worker's `fetch-pages-fixture` with that capability and a ready channel. K0's test-only `worker` row
   installs the capability without `GRANT`. The row exists only under `neo-test`.
3. It waits for the ready byte, with a 5 s deadline.

If any of that fails, the WM logs `DESKTOP fixture step=<step> errno=`, and every browser-net launch then fails with
`step=fixture`. The scenario fails at that line, not at a frame mismatch. The fixture is test-only, so its root-pattern
capability (needed to listen) is stated, not narrowed.

### 6.4 The kill-switch

"Bit for bit" in r1 was loose. It means **behaviour and the inherited state, checked by the scenarios**, not
executable bytes: N2 changes shared code (`spawn_browser` gains a branch), so the bytes of an off build can differ even
where its behaviour doesn't.

**With `browser-net` off** (S4b's feature set, on the N2 tree):
- `spawn_browser` passes the same two handles, the same budget, and the same runtime rights as S4b.
- There is no broker, no fixture, no DNS injection (the off scenarios don't have the kernel feature), and no fetched
  navigation.
- The off scenario is S4a's and S4b's existing scenarios, run on the N2 tree. They must pass unchanged.

**N2 adds negative required lines to those scenarios, via their xtask checks:**
- no `[ fetch-broker ]` line;
- no `DESKTOP apps browser broker` line;
- no `fixture` line;
- the browser's handle-table line from S4a reports its two inherited handles.

**With K1 and K2 off,** the kernel is today's: their own scenarios carry the controls (§3.2, §4.1).

## 7. Connectivity fault containment, I-14 (Atlas item 5)

N2 adds no driver, no interrupt handler and no device. Its traffic uses N1's existing path (the virtio-net/loopback
stack, under the existing containment). The three vectors:

### 7.1 (a) Lock isolation

These are the kernel paths N2 and K1/K2 run through, and the locks each takes. **None takes an AI-governance lock**
(`INFLIGHT`, `RECENCY`, `ARENA`, the reservation, `TABLE`):

| Path | Locks |
|---|---|
| `sys_net_dial_impl` | The per-process handle lock, only to snapshot the scope, dropped before DNS and TCP (6185-6187, CP-1). The TCP connection table in `tcp::insert_connection`. K1 adds `install_cap` with a parent, which is `CAP_GRAPH` and the handle lock, as `accept` already does (6030) |
| `SYS_GRANT` / `SYS_TRY_GRANT` / `complete_grant` | The channel lock (IRQ-safe), the donor's handle lock (dropped), then `CAP_GRAPH` and the recipient's handle lock (CP-87) |
| Spawn | The caller's handle lock, while resolving the handles (2160-2200), then process creation. The budgeted spawn's frame account (`mem-quota`) is the memory accounting, not the residency governance |
| Revoke, and K2's revoke in teardown | `CAP_GRAPH` and the handle locks it walks, as the existing revoke and `teardown` (3527) already take. K2 adds no lock. It runs `revoke` where `teardown` runs `retire` |
| TLS (`SYS_NET_TCP_ENABLE_TLS`) and socket I/O | The socket's own locks |

**Where network waits happen.**
- DNS, connect and TLS run inside the broker's syscalls.
- `sys_net_dial` holds no lock across DNS or TCP.
- An unready dial returns `EAGAIN` to user space. It doesn't park holding anything.

**The checks:**
- the N2 PRs' AAG lens (2) checks the table above against the code;
- K1 and K2 add a grep-checkable line in their PR bodies: none of the five governance lock names appear in the changed
  functions or their callees.

### 7.2 (b) Liveness

N2 adds no kernel thread and no interrupt work. The broker and the browser are ordinary budgeted user processes under
the scheduler's preemption. A stuck or flooding peer is bounded at each layer:

| Stall | Where | Bound |
|---|---|---|
| DNS that never answers; a connect that never completes | Broker | §4.4's per-request deadline (30 s), with `EAGAIN` retries that yield. **To confirm in the build:** the longest time one `sys_net_dial` call can block inside the kernel. If it can block past the deadline, the deadline is measured around it, and the build states that bound |
| TLS stalls | Broker | The per-wait 10 s timeout (`tls.rs`), inside the 30 s request deadline |
| A body that trickles | Broker | The 30 s deadline. `MAX_BODY` (16 MiB) bounds size |
| The broker stops receiving | Shim | **Fetch send becomes `try_send`.** A fetch that can't be sent within 5 s fails as a network error, and the shim marks the broker stalled: no further fetch is sent to it. The pump never parks in a send |
| The broker floods replies | Shim | **`poll` handles at most 32 messages per pump turn,** then returns to the pump, so the host's deadline check and the session poll still run |
| The broker accepts a fetch and never answers | Shim | **A per-fetch deadline of 35 s,** longer than the broker's 30 s so the broker normally answers first. Past it the shim fails the fetch, as for `broker_gone` |
| The page load never finishes | Browser | The host's load deadline (N1's pump timeout). The app then exits with a named code, the tie fires, and the WM reaps both |
| A stuck broker after its browser ended | WM | K2 removed its authority. `reap_dying` kills it after `EXIT_NS` without blocking |

The WM's own loop is unchanged in shape:
- the turns per app are bounded and its replies are `try_send` (5316-5336);
- reaps use `WNOHANG` with a kill deadline;
- the only new waits are §4.2's 2 s grants and §6.3's 5 s fixture ready, each bounded and inline at launch or startup.

The residency daemon and the I-2 direct-reclaim backstop are untouched: nothing here takes a CPU in the kernel.

### 7.3 (c) Memory isolation

- No new DMA.
- The broker's bytes cross the existing NIC/loopback path, whose DMA is already fenced under the existing IOMMU
  containment (N1's case).
- The broker and the browser hold no governance or tensor memory.
- The broker's buffers are its own heap.

## 8. Facts for N3

These are outside N2, recorded so N3 doesn't rediscover them:
- **The product image's kernel has ambient network syscalls** (§2). Any process there can open sockets. N3's product
  browser needs `net-dial-cap` in image A's kernel, and that closes the legacy path for every process. It is a
  product-wide change with its own review.
- **The wildcard scope is the root pattern, which can listen** (§3.3). N3 must keep a non-root port pattern, or split
  `LISTEN` from `DIAL`.
- **The URL source.** Arthur's intent replaces `browser-net-fixture`'s fixed URL, which lifts §6.1's `compile_error!`.

## 9. Concurrency (pitfall bank)

| Class | N2 / K1 / K2 | Discriminator |
|---|---|---|
| CP-53, the holder dies | The browser dies holding the broker channel. The broker dies under the shim | K2's tie (the browser's death revokes the broker's authority in teardown). The shim's `broker_gone` path, kept from N1. Controls C3 and C4 (§10) |
| CP-87, grant and revoke race | The runtime grant (§3.1.2) racing the WM's own revoke on an unwind path. K0's recipient check and `GRANT` strip in `complete_grant` | `complete_grant` holds `CAP_GRAPH` from the source lookup to the install. K0 checks and strips inside that section, never in a split. The existing `neo-test-cap-graph-revoke` grant leg covers it |
| CP-88, re-parent at retire | K2 changes retire to revoke for a tied capability | K2's own scenario: a tied capability's descendant in a third process is revoked, not re-parented, both when the tied process ends and when the holder closes the capability |
| CP-91, an `Arc` dropped under the lock | K2's revoke in teardown drops handles | The same `Detached` pattern as `teardown`: drop after the lock is released |
| CP-85, exit retires only the calling thread | As S4a | S4a's `finish` |
| CP-14, lost wakeup | The shim polls with `try_recv` on the pump (N1) | A fetch with no EOF inside the per-fetch deadline fails by name |
| CP-1, a new nested lock order | K1 adds `CAP_GRAPH` to dial's install, after the handle lock has been dropped | The same order as `accept` (6030). K1's scenario runs dials on two CPUs while another process revokes |

## 10. The scenario, its controls, and the frame oracle (Atlas item 6)

### 10.1 The positive scenario: `desktop_browser_net_boot`

**The page.** N2 gets its own fixture page and an oracle independent of S4b's bundled page. That page also shows a
red square at the origin, so a picture shared with N2 couldn't prove the fetch.
- `/n2/page.html`: a 302 to `/n2/page.html?final`.
- `/n2/b.css`: `#a` is **blue**, 120 x 80, at (40, 40), on white.
- The page's script fetches `http://phase4.test:4433/refused`, as N1's does.

The fixture adds these paths beside N1's. N1's paths are unchanged.

**The fetch oracle: exactly three shim fetch records, each with its outcome** (Atlas's count):
1. the document: 200, final URL `/n2/page.html?final`, `text/html`, more than 0 bytes;
2. `/n2/b.css`: 200, `text/css`, more than 0 bytes;
3. `http://phase4.test:4433/refused`: `PolicyRefused`.

`check_fetches` gains a parameterised form for N2's URLs, and N1's stays as it is.

**The frame oracle, F-N2.** A hand-derived 640 x 400 frame: white, with blue at x 40..160 and y 40..120. It is built
by `n2_frame()` from the rectangle, independently of the renderer, and its FNV-1a is recorded once outside the build,
as N1's F0 was.

**The capture.** S4a's on-screen check takes the window's client rectangle from the screen dump with the pointer
masked (`tools/xtask/src/main.rs` 28127-28174). The capture wrapper (28177-28213), which checks F1/F2 for S4a,
**gains an F-N2 mode**. The scenario's capture is triggered by the app's `load complete` line, so the dump is of the
loaded page.

**Correlation.** Each line carries the identities that tie it to this launch:
- the WM's spawn lines carry the broker's and the browser's pids, and the slot;
- the shim's fetch lines carry the browser's pid;
- the broker's lines carry its pid;
- the fixture's `served` lines carry the path.

The checker requires that the pids in the shim and broker lines are the ones the WM spawned, in one launch, and that
the fixture served exactly `/n2/page.html`, `/n2/page.html?final` and `/n2/b.css`.

**Required lines, beyond the fetches and the frame:**
- the broker's GRANT-absent self-check (§3.1.1);
- the browser's three handle-table `ok` lines (§3.5);
- the broker's `request scope revoked` per connection;
- the WM's spawn, grant and tie lines;
- at session end, the kernel's `cap tie revoked` line for the browser, before the WM's `client ended` line for it, and
  then the broker's reap.

N1's negative legs, the cookie (N-3) and history (N-4), carry over in the page's script.

### 10.2 Controls, each of which must fail where named

| Control | What it changes | Where it must fail |
|---|---|---|
| **C1. The stylesheet** (`browser-net-control-css`, test-only) | The fixture serves `/n2/b.css` with `#a` green | The frame assertion, at the first differing pixel (40, 40). The fetch oracle still passes, which shows the frame check is what catches it |
| **C2. No forwarding** (`browser-net-control-no-shim`) | The browser doesn't attach the shim | The fetch oracle (0 records) and the frame. The page can't load, because the browser has no other network path |
| **C3. The browser dies mid-fetch** (`browser-net-control-kill`) | The fixture's `/n2/slow` never finishes its body, and the scenario's script kills the browser from Arthur's side | Passes only if the kernel's `cap tie revoked` line comes before the browser's exit is reaped, the broker's next socket I/O fails with `EBADF` (K1's cascade), and the broker is reaped. With `cap-exit-tie` off, the same run must fail at the tie line |
| **C4. A stuck broker** (`browser-net-control-stall`) | The broker never answers (a test-only hold) | The shim's per-fetch deadline line, the app's named exit, the tie line, and the broker's kill by `reap_dying` |
| **C5. The second spawn fails** (`browser-net-control-browser-spawn`) | The browser's spawn is given an impossible budget | `step=browser-spawn`, then the revoke and the broker's kill and reap lines, and no browser |
| **C6. Product contamination** | Host test (§6.2) | The guard fails on the synthetic edge |
| **C7. The off build** | S4a's and S4b's scenarios on the N2 tree (§6.4) | They pass, with the negative lines |

Each `browser-net-control-*` feature is named under the guard's test-only rules and implies `browser-net-fixture`. The
control scenarios are where the lifetime claims are proven: eventual exit logs aren't enough (Atlas). C3 is the
zero-window check.

## 11. Invariants

- **C2, the browser holds no network authority.**
  - §3.5's checks enforce it.
  - K1 makes the broker's sockets non-delegable.
  - K0 decides who may hold a `NetDial`, and keeps `GRANT` out of the broker's copy.
- **The broker's authority ends with its browser.** K2 enforces it in the kernel; C3 is the discriminator.
- **I-14 is unaffected** (§7).
- **New syscall:** K2's `SYS_CAP_TIE`. **Changed kernel behaviour:** K0's holder table and K1's socket lineage. All
  three are feature-gated with
  kill-switches. There is no wire change to the fetch protocol. The broker's and browser's startup handle layouts
  change under `browser-net` only.

## 12. Steps

1. The PM decides:
   - K0 as the answer to D2 (§3.0, §3.1);
   - §3.1.2's runtime delivery;
   - L2 (§4.1);
   - placing the `MountAuthority`/`PowerControl` by-kind fix (§3.0).
2. N2-K0, then N2-K1, each on its own branch.
3. N2-K2's THINK, then the build.
4. The product-features guard lands.
5. N2, on `backup/ot61-n2-app-fetch` from `backup/ot61-n1-fetch-r3`, rebased onto the above. It stays branch-only
   while landing mode lasts.
6. N3: the URL from Arthur's intent, and §8's product facts.
7. N4: images, after their own survey (THINK N, D4).
