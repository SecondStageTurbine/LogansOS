<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 958 — MT7601U lease note, revision 3

**Verdict: OPEN / revise before implementation.** The owner-epoch transaction, fixed key-copy destination, intended successful-link lifecycle and revised observational diagnostics close their specific relay-946 findings. Remaining blockers are an incomplete and contradictory key inventory, admission racing device-state changes, inconsistent verdict retention/publication promises, USB retirement details, and corresponding test gaps. This is a design review: missing future implementation on main is not itself a failure.

The requested different-model review was performed by **GPT-6-Astra, high**, with the relay coordinator independently checking the cited source. Relays 937 and 946 used GPT-6.1-Sol. Reviewed the complete note at **`ed0e587eba931546d4c6da95af4631253625d590`**, including **`84ace0d65..ed0e587eb`**, on `claude/ot131-mt7601u-lenovo-lease`. The fetched branch had advanced to `a4de6eaf7808b09a188580cbc82250bb3ec09c89`; that later revision is **not** this review. All main source references below are pinned to **`e463a51e5c49963497537533540e7a2035d8120b`**. The RETURN branch starts from fetched `origin/main`, `183c36478a9fd09729b332898e48c3a7b80ec4c7`.

`note` means `docs/DESIGN-2026-12-13-mt7601u-lenovo-lease.md` at the reviewed commit; note citations give section and line. `driver` means `kernel/src/drivers/usb/mt7601u/mod.rs`; `xhci` means `kernel/src/drivers/usb/xhci.rs`; `process` means `kernel/src/sched/process.rs`; `syscall` means `kernel/src/arch/x86_64/syscall.rs`.

| Check | Result |
|---|---|
| 1. Inventory and matching guarantees | **OPEN** |
| 2. Owner loss versus admission; epoch-scoped status | **CLOSED as a design contract** |
| 3. Binding readiness, failure retirement and cancellation | **OPEN for concurrent state changes**; sequential rules closed |
| 4. Pending replacement and terminal-event retirement | **OPEN for overflow and event semantics**; replacement mechanism closed |
| 5. Abnormal USB retirement | **OPEN**; named command primitives exist |
| 6. Success without teardown; later link event | **CLOSED for this distinction**, subject to the contradictions in 1 and 4 |
| 7. Fixed-scratch copy-in | **CLOSED as a design contract** |
| 8. Observed-condition codebook changes | **CLOSED as a design contract** |
| 9. Negative controls and host/QEMU coverage | **OPEN for completeness** |

## 1. Key inventory and guarantees — OPEN

Note §2.2:115–127 now assigns owners, lifetimes and wipes to K1–K7. K1 is guarded user output; K2 is one fixed buffer **per in-flight call**; K3/K4 distinguish pending and active requests; K5 separates install scratch from live KCK/KEK; K6 identifies secret control transfers; K7 names hardware slots. Removing candidate PMK copies addresses `driver:577`, `:4062`, `:4111`. Current pairwise/group installations at `driver:3899` and `:3920` support the proposed one-pairwise/one-group slot model. No extra hardware slot is inferred merely from a GTK key index.

Three remaining problems prevent closure:

1. **Success and erasure promises conflict.** K5 retains KCK/KEK until teardown (§2.2:121; §2.6:281–283), while §2.3:163–166 says every exit wipes the handshake buffers, expressly including success. Also §2.2:107–109 promises every inventory buffer is zeroed on every controlled path, whereas §2.5:269–273 correctly permits terminal, unconfirmed erasure. **Sequence:** join completes, then a group rekey arrives. Wiping all K5 follows §2.3 but destroys the KCK/KEK required by §2.6; retaining them violates the blanket sentence. A retirement failure likewise cannot satisfy unconditional erasure and preservation of controller-owned storage. Main consumes KCK/KEK at `driver:3847`, `:3888`, `:3915`, `:3974`. State the guarantee per buffer lifetime, explicitly except quarantined/unconfirmed DMA, and rewrite step 6 to name only success scratch.
2. **Repo-owned unwrap copies are not enumerated.** Beyond caller `unwrapped` at `driver:3914`, `kernel/src/net/wpa/keywrap.rs:39` owns `r`, `:46` owns `block`, and `:56` makes `ga`. Decrypted material is copied at `:58`/`:60`; integrity failure returns at `:64`, and success copies plaintext to the caller at `:68`. These explicit repository buffers are not merely compiler spills or opaque RustCrypto internals excluded by §2.2:134–136. **Sequence:** unwrap succeeds and copies GTK-containing plaintext into guarded output; the caller installs and wipes that output, but helper-local plaintext remains outside the named wipe/probe set. Expand K5 into a counted subinventory covering these buffers on success and integrity failure, or expressly eliminate them through the guarded redesign. Also account for PRF output capacity and split destinations (`kernel/src/net/wpa/kdf.rs:38`, `:49`, `:100`–`:107`); full-capacity erasure must include the truncated PRF tail.
3. **Aggregate bounds need qualification.** §2.2:125–126 says K1/K2 for one join call, although K2's row allows one per in-flight call and no single-call rule is stated. K6's one-transfer bound needs retirement **before each retry**, or a bounded count of retained attempts. Main retries both halves of a key word at `driver:1321`/`:1329`; `xhci:2554` publishes a fresh setup entry each time. **Sequence:** a completion is missing and a retry is submitted while the old tracked entry remains live: two physical entries exist for one logical write. Define the physical attempt bound. K7 also remains present while online and belongs in the simultaneous at-rest description.

The input-event, compiler-spill, privileged-capture and unplug limitations remain legitimate stated limits. Explicit owned unwrap buffers should not be silently folded into those exclusions.

## 2. Admission versus loss of authority — CLOSED as a design contract

Note §2.4:181–202 closes the earlier check-then-enqueue race: sample E before the holder check, copy/validate, then admit under the leaf mailbox lock only if E matches. The removal hook increments the epoch, wipes/retires pending K3, and cancels older active work under that same lock. A delayed cancellation carries its retired epoch. §2.4:227–229 scopes status to the current epoch and returns an empty record for old-session metadata.

Verified `syscall:10511` checks the caller through `process:2432`, requiring InputSystem, USE and SYSTEM; `process:455`–`:459` makes that authority nondelegable. `process:2278` is the notification chokepoint: close/removal calls it at `:2400`, both revoke implementations at `:2450` and `:2466`, and drain at `:2494`. Exit drains the table at `process:3528`. These cover the named removal paths; main does not already have the proposed Wi-Fi hook.

Checked the three orderings: loss before E is sampled makes the holder check fail; loss between the holder check and admission makes E stale; loss after admission invalidates the accepted generation. An epoch-qualified delayed event cannot act on a newer owner, and the status filter closes the restarted-WM case. Keep the epoch sample synchronized, release the mailbox before acquiring the holder-table lock, and execute the loss hook synchronously at removal. Deferring the epoch bump would reopen the race.

“Cannot outlive its authority” means immediate invalidation plus bounded worker cancellation, not synchronous physical erasure at handle removal. §2.5:252–253 uses cancellation checkpoints, and hardware erasure can be unconfirmed. Apply that qualification to item 1's guarantees.

## 3. Bind readiness — OPEN for concurrent state changes

The sequential rules close the old defect: §2.4:211 and :220–225 admit in `Discovered`/`Bound`, retire and wipe pending work on binding failure, and allow CANCEL in every device state. Main scans at `driver:5063` before `BOUND` at `:5098` and device publication at `:5103`; failure returns exist at `:4978`, `:5020`, `:5060`, `:5065`.

**Remaining interleaving:** admission reads `Discovered` in validation row :217 and pauses. Bind fails and retires the currently empty pending slot. Admission resumes at :218, sees the owner epoch unchanged, and installs K3 after failure retirement has already run. The same ordering permits admission after a USB failure sets `Terminal`: readiness is checked before the lock, while the under-lock step expressly rechecks only the owner epoch.

Make device transitions and the final readiness check share the mailbox ordering point, or revalidate a device generation there. A failure/Terminal transition must wipe and retire already-pending requests and prevent dequeue into unavailable hardware. Test both transition orderings, not only “join accepted, then bind fails.” CANCEL must bypass JOIN-only readiness checks.

## 4. Retirement ring — OPEN for overflow and event semantics

**Closed:** §2.5:235–243 specifies 16 events under the mailbox lock, atomically erases replaced pending B and records its superseded event before writing C, prints one verdict per drained event, and counts overflow. B no longer retains its key to retain its result. This supplies history missing from main's aggregate outcome state (`driver:511`, `:516`, `:526`).

**Open, two sequences:**

- Hold the worker in a bounded operation while pending replacements create **17** terminal events. The 16-entry ring evicts an event and reports `verdicts_dropped`. That is counted loss, but cannot satisfy “every accepted request keeps its verdict” (revision text:7), “no accepted request vanishes” (§2.5:240), or exactly one verdict per accepted generation (§2.6:277; §3.1:312; §4.1:418). Choose a truthful bounded-loss contract and test emitted-plus-dropped accounting, or reserve completion capacity/backpressure before acceptance. A count cannot recover the dropped identity or verdict.
- A generation fails; §2.6:292 says teardown runs **after a failure verdict**, then :298 publishes a terminal event; §2.5:242 prints a verdict for every event. An online generation similarly gets its success verdict, later prints `link ended`, then executes that terminal-event step. The record `{owner_epoch,generation,stage,code}` has no event-kind distinction. These rules permit another verdict despite the prohibition. Define one commit point for a failed join's verdict after required cleanup; separately type lifecycle events or suppress join-verdict enqueue once the generation has a verdict. Later code 26/27 cleanup failures must obey this distinction too.

This is a contradictory specification, not an assertion that duplicate-producing code exists. Main's connected publication (`driver:3784`) and lease publication (`:5327`) are separate lifecycle boundaries the new protocol must represent.

## 5. Abnormal USB exits — OPEN; primitives verified

The high-level rule improves substantially (§2.5:259–273): track attempts across retries, retire normally or quiesce abnormally, erase only after controller ownership ends, apply the rule to chip clears, and terminalize with unconfirmed erasure on failure. Main embeds key words in EP0 setup parameters (`driver:1313`, `:1325`, `:1333`; `xhci:2549`, `:2559`) and can return without normal retirement (`xhci:2581`, `:2591`, `:2600`).

| Named main routine | What it provides |
|---|---|
| `xhci:1144`, `cmd_reset_endpoint` | Reset Endpoint with a deadline; returns `Option<completion_code>`; documented Halted-to-Stopped transition. |
| `xhci:1150`, `cmd_stop_endpoint` | Stop Endpoint with a deadline and command completion code; no secret-buffer wipe. |
| `xhci:1158`, `cmd_set_tr_dequeue` | Submits the supplied dequeue address/cycle and returns its completion code; submission is not successful repointing. |
| `xhci:2198`, `recover_endpoint_stop` | Selects Reset for Halted, Stop for other active states, no command for already Stopped; tests success against `Some(1)` at :2208/:2211. |
| `xhci:2226`, `recover_endpoint_requeue` | Reinitializes an `EndpointPipe` ring and sets its dequeue; not an EP0 secret-transfer retirement implementation. |

The primitives exist and can support the proposed work. **The bulk wrapper is not a turnkey ownership proof:** `recover_endpoint_until` retains `reset_or_stop_ok` at `xhci:2164` but, unless the deadline has passed, still calls requeue at `:2185` when that boolean is false. New EP0 code must gate subsequent actions on successful quiescence and successful Set TR Dequeue, with correct endpoint state and DCS.

Remaining defects:

1. **Set-dequeue failure is omitted from the terminal rule.** §2.5:269 lists stop/reset/clear failure, not failed or missing Set TR Dequeue completion. **Sequence:** Stop succeeds; Set TR Dequeue fails; code follows :266's assertion that ownership has returned and erases/reuses the old entry. The dequeue was never proven moved. Require successful completion; otherwise quarantine the allocation and terminalize without reuse/free. §2.6:297's blanket “zero ... any retained K6” must be conditional on retirement, with a named owner for quarantined K6 until reset/reboot. Include pending retirement from item 3.
2. **Whole-entry zeroing must preserve ownership metadata.** §2.5:262 says zero the setup TRB, and §4.1:453 requires the entry to read zero. Main `xhci:1959`–`:1965` publishes the cycle bit; `kernel/src/drivers/usb/xhci_ring_logic.rs:275` starts at cycle 1 and `:285`–`:294` toggles on wrap. **Sequence:** a cycle-1 setup completes and its whole entry is zeroed; after the consumer wraps to cycle 0, that old slot has the next-lap ownership bit despite never being newly published. Erase secret parameter/payload fields while preserving correct cycle/control metadata, or rebuild under proven quiescence with correct DCS. Require secret bytes zero and ownership valid, not every TRB byte zero.

Declaring the device terminal does not authorize wiping/freeing controller-owned storage. No hardware erasure success is claimed here.

## 6. Success and later link-ended line — CLOSED for this distinction

Note §2.6:277–291 leaves a successful link online, retains K4 and KCK/KEK, wipes success scratch only, and treats subsequent replacement, cancellation, owner loss, down or link loss as a lifecycle line rather than another verdict. §4.2:465 requires the link still up after the cold-proof result. This closes relay 946's “tear down, then claim online” defect. Main `driver:3784` publishes connected state and `:5319`–`:5327` establishes bound lease/link state; neither alone supplies the proposed DNS/TCP acceptance proof.

The conflicting K5 wipe sentence and unconditional terminal event remain open under items 1 and 4. Reconcile them before implementing this intended lifecycle.

## 7. Fixed-scratch copy-in — CLOSED as a design contract

Note §2.3:153–161 forbids allocating `copy_user_bytes`, copies through fault-tolerant `user_copy` directly into guarded 32-byte K2, wipes partial-copy scratch on every return, and queues nothing after a user-wipe fault. This matches main: `syscall:1824` reserves capacity, `:1827` copies before length is set at `:1828`, so an error leaves no successful return buffer for the caller to erase. `syscall:1759` accepts a caller-owned destination; `:1776` prechecks writability; `:1972` zeroes user bytes recoverably. The TLS precedent at `syscall:6294`–`:6322` does not promise complete user erasure after a mapping race.

Clarify §2.4:215's “SSID and key into K2”: a 32-byte SSID and 32-byte key cannot coexist in the 32-byte K2. Give the SSID separate bounded nonsecret storage. This does not reopen the fixed **key**-copy choice or prove excluded compiler copies absent.

## 8. Codebook changes — CLOSED as observed conditions

Checked §3.1:318–339 and §3.2:350–359 against pinned main. These are future-emitter contracts, not claims that main already prints the replacement text.

| Change | Evidence |
|---|---|
| Exact module length including long; enumerated controller classification | §1.3:68–75 and §3.3:370–371 remove short-only and socket-implies-controller assumptions. Main firmware lookup is inside bind at `driver:2034`; enumeration is visible at `:4974`. |
| EEPROM I/O versus content; deferred calibration | Code 23 separates observations; code 25 maps deferred failure at `driver:3772`. |
| Key-transfer/chip-clear uncertainty | Codes 26/27 report failed retirement/confirmation, not erasure. Main abnormal exits are `xhci:2581`, `:2591`, `:2600`; emission timing remains item 4. |
| Refusals versus accepted requests | §2.4:178–179 removes code 40 from worker verdicts. Codes 41–44 describe actual supersession/cancel/down/loss before online; removal hook site is `process:2278`. |
| M3 MIC, parse and unwrap | Codes 74–76 map to `driver:3889`, `:3891`, `:3963`; password guidance is labelled advice. Code 71 requires observed deauth/disassoc. |
| NAK | Code 82 requires a recorded observation. The note acknowledges `kernel/src/net/dhcpv4.rs:331` currently drops non-Offer/non-Ack; a timeout cannot manufacture NAK. |
| Retained causal diagnostic | §3.2:359 replaces the inference at `driver:3864` with `m3 not received directed_rx=N`. Correct-password packet loss no longer implies AP rejection. |

Scan/match/status/timeout codes remain observations. Online 0 requires lease, DNS and TCP over the intended interface; 90/91 describe probe failures. No revised code requires inferring a root cause from missing traffic.

## 9. Tests and negative controls — OPEN for completeness

**Closed improvements:** §4.1:403–404 requires retained-copy/output negative controls for every secrecy oracle. Host cases name admission/removal races, delayed old epochs, pending B replaced by C, bind failure, online/link-ended and overflow. K2 faults at 0/1/16/31 bytes are specified. `wifi_join_secret` drives real syscall/mailbox/epoch/worker/retirement with a scripted radio and names close/revoke/drain, WM death/restart status, mid-copy/mid-wipe faults, bad inputs and replacement. The framebuffer checks expected fixed-mask pixels and the remaining frame, with an explicit secret-rendering negative control. `secret_usb_transfer` separately exercises actual xHCI.

This improves on main's inject-driven DORA (`kernel/src/test_harness.rs:19773`) and separate SAE seam (`:19867`). Neither is evidence that the new tests passed.

**Missing or contradictory coverage, with escaping cases:**

- The bind case is join-then-fail. Pause after readiness validation, fail bind or enter Terminal, then resume admission: item 3 escapes the sequential case. Cover both transition orderings and already-pending work on terminalization.
- Create 17 terminal events before draining: the overflow cell and exactly-one-per-generation assertion at §4.1:418 cannot both pass under the stated drop policy. Use item 4's repaired delivery contract and intentional lost/duplicate-event controls. A leak-only control does not validate event identity/order.
- The USB list at :449–455 omits **desync, failed Set TR Dequeue, reset failure, chip-clear failure/code 27, ring wrap, and late-completion/retry ownership**. Stop timeout alone is insufficient. For example, Set TR Dequeue fails after Stop succeeds: the listed successful-retirement probes can pass while that untested branch releases unsafe storage. Check quarantine ownership, no reuse/free, pending retirement and new-request refusal. Normal completion requires no Stop/Reset, contradicting :453–454's blanket “only after” requirement. Split normal and forced-retirement oracles and preserve metadata as item 5 requires.
- Retain `keywrap.rs`'s `r` or `block` while wiping caller output: the named storage/output probes can still pass. Add every owned sub-buffer from item 1 to the probe and deliberate-leak controls, including integrity-failure paths and PRF capacity tails.
- Explicitly straddle a page boundary in the mid-copy/mid-wipe fixture, or pause inside the copy: a 32-byte key need not reach the between-pages hook at :433. Inspect K2 before its syscall frame is reused; a later teardown-time zero check alone does not prove its historical wipe. Include online/rekey scratch checks while verifying KCK/KEK survive until teardown.

The separate secret-page rung remains responsible for ordinary unmap and exit ordering; §2.3:146 correctly places wiping after shootdown and before free. The proposed tests establish owned-buffer/output guarantees, not excluded physical/compiler/input copies.

## Prior art, pitfall bank, execution and cleanup

**Required sections present.** §6:485–497 retains dated upstream pins/licences, marks iwd/hostap unchecked, and relies explicitly on relay 937's upstream verification. No fresh upstream or firmware fetch was performed. The guarded-output comparison is supported by `userland/vault-core/src/lib.rs:126`–`:131`; the lock-screen caveats remain in the survey. §3.3:382–397 supplies the traps/isolation distinction; §5:476–483 requires concurrency-bank consultation, owner-hook/handle-lock review, bounded waits, leaf mailbox and IF-off device operations. Main TX/RX share the device mutex at `driver:4878`/`:4889`, so those obligations are relevant. Containment remains open for the admission and USB cases above.

Ran fetch, dispatch/queue/prior-RETURN reads, exact-commit diff and numbered source inspection, exact-symbol searches, and RETURN whitespace/scope/public-path checks. Semantic-search health was unavailable; direct reads were used. **No build, host tests, QEMU, hardware run, close gate or disk reclaim was run.** Proposed tests were reviewed as specifications; none is reported as an executed pass. This relay changes only this RETURN and does not authorize implementation or decide firmware distribution.

Cleanup: no throwaway checkout/worktree, downloaded artifact or build output was created for this relay; nothing removed, and pre-existing work was left alone.
