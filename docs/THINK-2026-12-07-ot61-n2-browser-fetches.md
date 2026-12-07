<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# THINK: OT-61 N2, the browser app loads a page through its own fetch broker

Status: design note for the PM's D1-D4; nothing built yet. By Seat D. N2 is the slice after S4b. It changes what the
WM does (it spawns a second process per browser and hands out a dial capability), so per the PM's rule this note
comes first. It builds on the r3 stack, as these branches:
- S3b: `backup/ot61-s3b-click-r3`;
- S4a: `backup/ot61-s4a-window-r3`;
- S4b: `backup/ot61-s4b-click-r3` @ `e106f191`;
- N1: `backup/ot61-n1-fetch-r3` @ `fc6a8e18`, on top of S4b.

## 1. What N2 has to show

S4a/S4b's browser app renders a bundled `about:srcdoc` page in its window. N1 proved, in a probe, that Servo's script
loads an `https://` page through the fetch broker, the content process holding no dial capability. N2 joins the two:

- the real WM launches the browser app;
- the app's page comes over HTTPS through a fetch broker that belongs to that browser;
- the frame is checked on screen, as S4a's is.

The browser still holds no dial capability (C2). N2 is the step from "a probe can" to "the app does".

## 2. What the code says (read, not assumed)

- **The WM spawns the browser** in `spawn_browser` (`neo-init/src/desktop_session.rs` 5074-5119). It passes two
  handles: the session channel's client end, and a browser-runtime cap derived down to `USE|GRANT` + `THREAD_SPAWN`.
  The spawn is budgeted: 512 MiB with `browser-script` (S4a D3).
- **Init's dial capability.** On a `net-dial-cap` kernel the session root (init) receives the root `NetDialCap` at
  spawn (`kernel/src/main.rs` 1190-1193, `root_inherited_caps`). Image A's kernel does **not** have `net-dial-cap`:
  `PRODUCT_IMAGE_KERNEL_FEATURES` lacks it. So N2 is a scenario build, and the product image is unchanged.
- **The broker** (`userland/fetch-broker`) takes handle 0 = its channel to one content process and handle 1 = a
  dial cap. Its own work:
  - it derives a GRANT-less request root;
  - it closes the cap it was given;
  - each request's scope is narrowed to public addresses;
  - it exits when its channel closes (`main.rs` 64-72).

  Today neo-init's `fetch_broker_tests` (`neo-init/src/main.rs`) and N1's kernel harness spawn it.
- **N1's shim** (`script-closure-probe/src/fetch_shim.rs`) and the host's `ResourceHook` / `spawn_url` are on
  `backup/ot61-n1-fetch-r3`. The browser app (`browser_script.rs`) uses the same host, so it can attach the shim
  unchanged.
- **The fixture.** The hermetic HTTPS fixture (`fetch-pages-fixture`, N1) is a neo-worker role. It needs a dial cap
  to listen, and DNS for `phase4.test` injected by the kernel harness.

## 3. Decisions for the PM

- **D1. Who spawns the broker.**
  - (a) **The WM, in `spawn_browser`** (recommended):
    - it creates one channel, spawns the broker with one end and a dial cap derived for it (D2), and gives the
      browser the other end as its third handle;
    - the broker's lifetime follows the browser's: the browser's exit closes the channel and the broker exits;
    - the WM reaps the broker with the browser, logging its exit code.
  - (b) A broker shared by every browser, started at session start: fewer processes, but one browser's requests
    could see or starve another's. It goes against THINK r5's one-content-process-per-broker design.
  - (c) The browser spawns its own broker: it would need the dial cap to hand on, which breaks C2.
- **D2. The dial cap the broker gets.**
  - (a) **Derived by the WM from its root**, `USE|DERIVE|REVOKE` + `DIAL` (+ `NON_PUBLIC` only in the fixture build),
    without `GRANT` (recommended). The broker narrows further per request as today. The WM revokes it when the browser
    ends, so a broker that outlives its channel can dial nothing.
  - (b) The root cap itself: the broker already closes it, but the WM would be handing on GRANT.
- **D3. Where the page's URL comes from.**
  - (a) **A fixed URL in a scenario feature (`browser-net-fixture`)** for N2 (recommended): `https://phase4.test:4433/`,
    N1's page.
  - (b) Arthur's intent (`open browser <url>` through `OP_LAUNCH`'s argument). That is the product shape, but it adds a
    launch argument (wire) and the Arthur side, so it should be its own slice (N3) after N2 proves the path.
- **D4. Who starts the fixture in the desktop scenario.**
  - (a) **The WM, test-only (`browser-net-fixture`)**: at session start it spawns neo-worker's `fetch-pages-fixture`
    with a ready channel and a dial cap derived for listening, before Home is ready (recommended). The kernel harness
    injects DNS for the scenario, as for `fetch_broker`.
  - (b) The kernel harness spawns it beside init. The harness can't easily hand the fixture's ready signal to the
    browser, and the WM would race it.

## 4. N2, as built under the recommendations

- **Features.**
  - neo-init `browser-net` (on top of `browser-script`, and only on a `net-dial-cap` kernel): the WM spawns the broker
    with each browser. Its kill-switch: off means today's `spawn_browser`, exactly.
  - `browser-net-fixture`, test-only: the fixture at session start and the fixed URL. It is named `*-fixture`, so
    the product-features guard rejects it from any product build.
- **The app.** `browser_script.rs`, with `browser-net`, does three things:
  - it finds its broker channel (its only channel besides the session);
  - it attaches N1's shim;
  - it calls `spawn_url` in place of `spawn_sized`'s srcdoc.

  The frame oracle is N1's F0 at the window's 640 x 400: white, with `#a` red 100 x 100 at the origin. The window's
  on-screen check is S4a's (`check_browser_script_screen`, masked arrow).
- **The scenario.** `desktop_browser_net_boot`: S4a's `open browser`, the page through the broker, F0 on screen. It
  requires:
  - the shim's fetch log (exactly the document and `/a.css`);
  - the broker's `request scope revoked`;
  - the WM's broker spawn and reap lines;
  - the fixture's three served paths.

  N1's negative legs, the cookie (N-3) and history (N-4), carry over in the page's script.

## 4a. Containment, point by point (added for relay 757; §1-§4 are as reviewed at `01d90f9b`)

**The browser never holds a dial capability.**
- `spawn_browser` hands the browser exactly three handles:
  - the session channel's client end;
  - the derived browser-runtime cap;
  - the broker channel's browser end.
- The WM's root `NetDial` is never in a spawn list or a grant call for the browser.
- The app checks its own handle table before it fetches anything (T2: runtime, two channels, no `NetDial`), and exits
  with a named code otherwise. The scenario requires that check's `ok` line.

**The broker's capability can't be passed on, on any of the four paths that move a handle.**
- Each of the four refuses a source without the `GRANT` meta right:
  - `SYS_GRANT` (`syscall.rs` 9431);
  - `SYS_TRY_GRANT` (7014);
  - spawn inheritance, shared by every spawn syscall through `sys_spawn_impl` (2191);
  - the install every grant ends in (`process.rs` `grant_install`, 4248).
- The WM derives the broker's cap without `GRANT` (D2 a). The broker then derives its request root without `GRANT`
  and closes the cap it was given (`fetch-broker/src/main.rs`, `request_root`), and every per-request scope inherits
  that.
- None of the four paths refuses `NetDial` *by kind*, as they do the installer, the system store, ArthurStore and so
  on. So the containment rests on the rights, the general rule. **Question for the reviewer and the PM:** should
  `NetDial` get by-kind refusals too (a kernel change of its own, outside N2), so a future `GRANT`-bearing dial cap
  can't leak by mistake? N2 doesn't need it, but it would make the rights mistake impossible rather than unlikely.

**The broker never outlives its browser with a live capability.** `spawn_browser` with `browser-net` works in this
order:
1. Derive the broker's dial cap (`D`, no `GRANT`).
2. Create the broker channel, keeping the WM's copies of both ends. A channel end is closed per handle, so the WM's
   copies keep the peers' ends open; it never reads or writes them.
3. Spawn the broker with (`A`, `D`).
4. Spawn the browser with its three handles.

Each failure has its unwind:
- **Step 3 fails:** revoke `D`, close both ends, and the launch fails as a spawn error today does (logged `DESKTOP apps
  browser broker-spawn errno=`). No browser runs without its broker.
- **Step 4 fails:**
  - revoke `D` (the broker's scopes go with it, since revoke reaches derived children);
  - close the WM's channel copies, so the broker's `recv` fails and it exits;
  - reap the broker, bounded, with a `sys_kill` after the bound;
  - log each step.
- **The browser ends** (the client-ended path), with the same three steps as step 4's failure: revoke `D` first, so a
  broker stuck in a request can dial nothing more, then close the copies, then a bounded reap with a kill after it.
  The scenario requires the broker's reap line after the browser's.

`D` is revoked before anything else on every path out, so no window exists in which a broker without a browser holds
a live dial cap.

**The WM stays out of the data path.**
- The WM creates the broker channel and keeps its copies only for lifetime, as above. It has no code that receives
  on or sends to them: they live in a `BrokerLink { channel_copies, dial, process }` with no read path, so the claim
  can be checked by reading that one type.
- Every FETCH, HEAD, BODY and END goes browser ↔ broker.

**Each test-only part has a guard that keeps it out of a shipped image.**
- **`browser-net-fixture`, the neo-init feature** that starts the fixture and fixes the URL:
  - its name ends in `-fixture`, so the product-features guard (`backup/product-userland-feature-guard`) fails any
    product build that reaches it;
  - it also gets a `compile_error!` against `product-integration`, like the `lock-switch-test` belt, so any build of
    neo-init that names both fails.
- **The fixture start:** code under `browser-net-fixture` only.
- **The kernel's DNS injection for `phase4.test`:** in `test_harness.rs`, under the scenario's `neo-test-*` feature.
  `test_harness` compiles only with `neo-test` (`kernel/src/main.rs`), and `product_features_tests` proves no
  product root reaches a `neo-test*` feature.
- **The broker's `fixture-loopback` allowance**, which keeps `NON_PUBLIC` for `phase4.test`:
  - the fetch-broker crate builds it only for the scenarios that stage it;
  - the product-features guard names it (`TEST_ONLY_BY_NAME`);
  - image A doesn't build the broker at all.

## 5. Traps

| Trap | Discriminator |
|---|---|
| T1. The broker outlives the browser (a stuck request) | The WM revokes the broker's dial scope and reaps it with the browser; the scenario requires the broker's exit line after the browser's |
| T2. The WM hands the browser a dial cap by mistake | The app checks its handle table as N1's N-1 does: runtime, session, broker channel, and no `NetDial` |
| T3. The fixture isn't listening when the broker dials | The fixture's ready channel: the WM spawns the browser only after `ready` (test-only) |
| T4. The WM's 2 s handshake | The app does S4a's handshake before the engine and the fetch, as now |
| T5. A product image reaches `browser-net-fixture` | The product-features guard (`backup/product-userland-feature-guard`) fails on a `*-fixture` feature |

## 6. Concurrency (pitfall bank)

| Class | N2 | Discriminator |
|---|---|---|
| CP-53 the holder dies | Touches: the browser dies with the broker's channel open, or the broker dies under the shim | The broker exits on `recv` < 0. The shim's `broker_gone` path ends every fetch (N1). The WM logs both exits |
| CP-85 exit retires only the calling thread | As S4a | S4a's `finish` |
| CP-14 lost wakeup | As N1: the shim polls with `try_recv` on the pump | A fetch with no EOF inside the load's bound |

## 7. Kill-switch, invariants

- With `browser-net` off, `spawn_browser` and the app are S4b's, bit for bit.
- C2: the browser never holds a dial cap (T2's check). The broker's cap is derived without GRANT and revoked at the
  browser's end.
- I-14 is unaffected: no driver, and the broker's DMA is the NIC's, as for N1.
- No new syscall, and no wire change.

## 8. Steps

1. The PM decides D1-D4.
2. N2 on `backup/ot61-n2-app-fetch`, from `backup/ot61-n1-fetch-r3`, branch-only while landing mode lasts.
3. N3: the URL from Arthur's intent.
4. N4: images, after their own survey (THINK N, D4).
