<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — relay 967 — MT7601U lease note, revision 4

**Verdict: A is ready for a host/QEMU build dispatch; B needs two small specification repairs first.** The relay-958 erasure, verdict-capacity and USB-retirement findings are closed as design contracts. The device-state ordering defect is repaired, but the new table leaves a pending join alive through `Online` CANCEL. Its test matrix needs that sequence, and the USB normal-completion fixture needs a request its target actually accepts. These are design findings, not failures merely because future code is absent from main.

Reviewed the entire note at **`3a63706c99819ddb2a9afeee7c17422cbec67c6c`**, including the requested **`a4de6eaf7..3a63706c9`**, on `claude/ot131-mt7601u-lenovo-lease`. The fetched review branch tip was exactly that commit. Main references and the RETURN branch base are **`38abe4c6748b87f2c74f8ae2dc752190d2acc7c4`**. The main driver, xHCI, keywrap and KDF files have not changed from the note's `e463a51e5` source snapshot.

`note` means `docs/DESIGN-2026-12-13-mt7601u-lenovo-lease.md` at the reviewed commit; citations give its section and line. `driver` means `kernel/src/drivers/usb/mt7601u/mod.rs`; `xhci` means `kernel/src/drivers/usb/xhci.rs`; `ring` means `kernel/src/drivers/usb/xhci_ring_logic.rs`; `process` means `kernel/src/sched/process.rs`; `syscall` means `kernel/src/arch/x86_64/syscall.rs`.

| Relay-958 item | Revision-4 disposition |
|---|---|
| 1. Per-copy inventory, lifetime contradictions and bounds | **CLOSED as a design contract**, with implementation clarifications below |
| 3. Admission versus device state | **OPEN** for the Online/pending/CANCEL cell; old validation-versus-transition race closed |
| 4. Verdict retention and event semantics | **CLOSED as a design contract**; pending cancellation must actually invoke it (item 3) |
| 5. USB ownership and erasure | **CLOSED as a design contract**; normal test fixture issue is item 9 |
| 9. Coverage and controls | **OPEN** for the cancellation sequence and normal USB fixture |

## 1. Per-copy erasure — CLOSED

Checked §2.2:112–147, §2.3:159–167, §2.5:275–301, §2.6:309–323 and the author's reconciliation in §2.7:334–337.

| Earlier finding | Revised rule and main evidence |
|---|---|
| Success wiped material needed for rekey | K5b expressly survives online (§2.2:127); success wipes only K5a/c/d and retired K6 (§2.6:309). Main consumes KCK for MICs at `driver:3847`, `:3888`, `:3974`, and KEK for unwrap at `:3915`. |
| Blanket erasure contradicted quarantine | §2.2:112 makes the per-copy table authoritative, with quarantine columns for K6/K7. §2.6:321 excludes quarantined K6 from worker erasure. The old unconditional inventory-wide wipe sentence is gone. Main's abnormal exits are `xhci:2581`, `:2591`, `:2600`. |
| PRF tail and split copies | K5a names full allocated capacity and its truncated tail; K5b/c separate retained confirmation/encryption keys from install scratch (§2.2:126–128). `kernel/src/net/wpa/kdf.rs:38` allocates rounded capacity, `:49` truncates length, and `:100`–`:107` split the result. |
| Unwrap-owned buffers | K5d names `r`, `block`, `ga`, plaintext and output, with a caller-supplied guard and success/integrity-error cleanup (§2.2:129). Main's explicit copies are `kernel/src/net/wpa/keywrap.rs:39`, `:46`, `:56`, `:58`, `:60`, `:68`; the integrity-failure return is `:64`. These are no longer excluded as library temporaries. |
| Concurrent syscalls | K2 is one per in-flight call (§2.2:123, :134), wiped before each return (§2.4:227). This avoids main's partially initialized heap-copy path at `syscall:1822`–`:1828`; user-wipe refusal follows the existing precedent at `syscall:6316`. |
| Retry accumulation | K6 permits only one **unretired** physical attempt per logical write: each retry follows retirement; failure to retire ends the device (§2.2:130; §2.5:276). Main retries both register halves at `driver:1321` and `:1329`, each publishing a new setup at `xhci:2554`. The bound is simultaneous ownership, not a lifetime prohibition on sequential retries. |
| Hardware omitted at rest | §2.2:133 includes K7 alongside K3/K4/K5b. Main installs one pairwise slot at `driver:3899` and one group slot at `:3920`. |

**Group-rekey-after-join now has one answer:** derive and split; erase full K5a; install TK/GTK and erase their scratch and retired transfers; publish online while retaining K4/K5b/K7; receive a group rekey, use retained KCK/KEK, erase that unwrap/install scratch; erase retained software keys and clear hardware slots when the generation ends. A retirement failure instead preserves quarantined storage and reports unconfirmed erasure. No success-time teardown is required.

I found no remaining direct contradiction between the success-retention and quarantine sentences. Read §2.3:166's “Every wipe runs on all returns” within the row's lifetime, not as a reintroduction of the removed blanket handshake wipe. The remaining contradictory cancellation prescriptions are in item 3, not this erasure/success sequence.

Implementation notes, not new failures: spell the K6 bound “one unretired attempt”; distinguish the unwrap helper's internal scratch (wipe on helper return) from its caller output (retain through install, then wipe). Include the accumulator at `keywrap.rs:37` in the “no other locals” redesign. Main's full-key CPU scratch `key_data` at `driver:3489` spans several no-data register writes (`:3492`–`:3494`); it must be eliminated or explicitly guarded through the install, not mistaken for a controller-owned data stage and wiped halfway through writing the key. These are concrete checks on implementing the table, not permission to exempt repository-owned copies.

## 3. Device transitions and admission — OPEN for one cell

**The relay-958 race is closed.** Device state and the owner epoch share the leaf mailbox lock (§2.4:174–184). Every transition takes it and admission rechecks state there after copy and user wipe (§2.4:222–227). A transition cannot retire an empty K3 and then be followed by an admission based only on an earlier readiness read. Main's relevant binding sequence remains scan at `driver:5063`, failures at `:4978`, `:5020`, `:5060`, `:5065`, and publication at `:5098`/`:5103`.

I walked both orders of the requested pairs, including the pending/active distinction:

| Concurrent pair | Admission first | Other event first | Result |
|---|---|---|---|
| JOIN / bind finishing | `Discovered` admits into K3; bind completion makes the device ready, then worker dequeues | Ready `Idle` admits and worker dequeues | Ordering is sound. Bind-finished is missing as a literal table column; make the `Discovered`→`Idle`/worker-wakeup rule explicit. |
| JOIN / bind failing | K3 is wiped and its reserved verdict filled with the bind code | State is `Terminal`/`Absent`; JOIN returns `ENODEV`, wipes K2, reserves nothing | Closed by §2.4:201, :224. |
| JOIN / unplug | Pending work is retired; active work cancels and tears down with hardware erasure unconfirmed | `Absent` rejects JOIN | Closed by K3's device-retirement rule (§2.2:124), pending-verdict rule (§2.5:259), and §2.4:201–204. Expand the Online cell to state its pending action rather than relying on those shared rules. |
| JOIN / owner loss | Hook wipes pending work and invalidates older active work | Stale E fails `EPERM`; a caller that already lost its handle fails the authority check | Closed by §2.4:203–204, :223, :229–234. |
| JOIN / CANCEL | In `Discovered`, `Idle` and `Joining`, CANCEL removes K3; in `Online` the cell omits that action | A later JOIN is new work and may be admitted; CANCEL is not a permanent device disable | **Open in Online**, below. `Absent`/`Disabled`/`Terminal` reject JOIN while still accepting a well-formed authorized CANCEL. |

**Concrete remaining interleaving:** A has published success and remains `Online`. JOIN B is admitted into K3 by §2.4:204's “as Joining” rule and requests cancellation of A. Before the worker reaches its next checkpoint, CANCEL executes while the state is still `Online`. That cell only raises `cancel_through` and ends the online generation; unlike the `Joining` cell at :203 it does not wipe K3. If the threshold covers the active generation A, the worker then tears A down and dequeues B under §2.6:312–323: B can connect after the CANCEL that should have retired it. If the author intends the threshold to cover B too, specify that and the immediate pending wipe/verdict; a later checkpoint on dequeue does not supply the omitted under-lock retirement. The cell currently permits these different outcomes.

The conflicting prescriptions are **§2.4:203, CANCEL “raises cancel_through and wipes K3”**, versus **§2.4:204, CANCEL “raises cancel_through; the online generation gets link ended reason=cancel”**, followed by **§2.6:316/:323, dequeue the next request**. §2.5:259 identifies who fills a pending cancelled verdict but does not make the Online cell actually retire B. Holding the lock serializes the wrong action just as well as the correct one.

Repair: make pending retirement common to CANCEL in every state: wipe K3 and fill its reservation once with cancelled/confirmed, then separately cancel the active/online generation. Apply the same explicit common pending action to terminal/unplug rows. A main integration anchor is `driver:5112`/`:5119`/`:5327`, where the current path resets and later publishes link state; it has no future K3/Online cancellation protocol to inherit. TX/RX still share the device mutex at `driver:4878`/`:4889`.

**Table-completeness note:** §2.4:197 has no bind-finished, dequeue, join-success or teardown-complete columns. Their ordinary outcomes can be inferred from the state definitions/lifecycle; I am not treating their absence alone as a demonstrated unsafe interleaving. Still, “every state × every event” in §4.1:447 needs those transitions and their guards written down. In particular, publish ready only once the device object exists (`driver:5098` currently precedes `:5103`), and do not let delayed bind completion overwrite `Absent`/`Terminal` after unplug/failure.

Owner-loss enforcement sites remain valid: `syscall:10511` checks the holder via `process:2432`; removal notifications are `process:2278`, called by close `:2400`, revoke `:2450`/`:2466`, drain `:2494`, and exit through `:3528`. The synchronous epoch bump and acyclic handle-table→mailbox order remain required, not an asynchronously delivered substitute.

## 4. Verdicts — CLOSED

Checked §2.4:225, §2.5:249–273, §2.6:305–323 and §3.1:349–379.

- Admission reserves a slot before replacing/admitting work. With all 16 slots reserved, JOIN 17 gets synchronous `EAGAIN`; it receives no generation and causes no eviction. Pending replacement fills the old reservation before reusing K3. No dropped-identity counter substitutes for delivery.
- Pending retirement fills its own reservation after its software wipe; it has no installed hardware to tear down. Active failure fills once after teardown. A later cleanup failure changes `erasure` to unconfirmed while preserving the first terminal condition, unless retirement failure itself was that first condition.
- Success consumes its one verdict. Subsequent teardown produces typed `LinkEnded`, not another `Verdict`. Codes 26/27 obey that distinction. Slots are printed in generation order and freed by the worker; later filled slots must wait for an earlier unfilled reservation.

Main's separate connected/lease boundaries (`driver:3981`, `:5327`) and shared DHCP client (`kernel/src/net/dhcpv4.rs:23`) require this new lifecycle rather than treating every link transition as a join result. The existing aggregate state is not a verdict history. No remaining overflow or double-verdict contradiction was found. Item 3 still has to route every cancelled pending request into this otherwise coherent protocol.

## 5. USB retirement — CLOSED

The specified sequence in §2.5:275–301 now matches the constraints in main's ring code:

| Path | Checked rule and source |
|---|---|
| Normal completion | Erase setup parameter bytes and owned data only; preserve status/control/cycle. `xhci:2549` constructs the secret-bearing parameter; `:2559` publishes it. `xhci:1959`–`:1965` arms producer ownership; `ring:275`, `:285`–`:294` establish initial cycle and wrap. Clearing the complete TRB could publish the wrong lap. |
| Missing completion, stall, desync | State-appropriate Reset/Stop, successful completion code 1, then successful Set TR Dequeue with correct post-attempt address/DCS, then erasure. Primitives are `xhci:1144`, `:1150`, `:1158`; state selection and code checks are `:2205`–`:2216`. Already Stopped needs no extra stop. |
| Unsafe existing wrapper | The note expressly avoids it: `xhci:2164` records the stop result, but `:2185` can requeue without requiring it to be true. New EP0 retirement must not reuse that as an ownership proof. |
| Any retirement failure | Quarantine, no EP0 reuse, terminalize and retire pending work. No erase/free/retry after a failed Set TR Dequeue. Release quarantine only after successful slot disable/reset establishes ownership return; unplug alone is not that proof. Main's `ClaimedDevice::teardown` at `xhci:2522` merely clears DCBAA and is not the promised Disable Slot operation. |
| Late events and retry | Ignore/count retired-attempt events; never create another physical attempt while the prior one remains unretired. Main's generic event wait (`xhci:957`, `:970`) and status-pointer comparison (`:2584`) need the specified tracking layer; neither already implements it. |

Implementation obligations: normal retirement must recognize completion of the entire tracked transfer, not any intermediate event. Dequeue must pass all of Setup/Data/Status as applicable, including Link-TRB wrap. Preserve quarantine ownership of the backing allocation, not just a borrowed TRB reference. Late-event filtering must distinguish slot/endpoint and prevent an old pointer from being mistaken for a reused attempt; `xhci:490`/`:910` retain pending events and `ring:293` reuses ring indices. Include the wrap/late-event combination in the implementation review. These are checks of the stated contract, not claims that the future implementation has already failed them.

## 9. Tests and controls — OPEN for two repairs

Most relay-958 omissions are now explicitly covered:

| Item | Revised coverage and negative control |
|---|---|
| 1, copies/lifetimes | §4.1:462–467: K2 partial copies inspected before frame reuse; PRF capacity tail; unwrap success and integrity failure, with retained-`r` and retained-`block` controls. §4.1:456/:486–488 checks retained online K5b and erased success scratch. The general retained-copy/output controls are mandatory at :443–444. |
| 2, owner admission | §4.1:454–455/:473–476: each transaction step, old epoch, close/revoke/drain, WM death/status, page-straddling copy/wipe races. Add an explicit bypass-epoch-check mutation so the negative control is named, not merely covered by the blanket instruction. Main hooks: `process:2278`, `:2400`, `:2450`, `:2466`, `:2494`. |
| 3, device admission | §4.1:447–452/:479: transition-before-admission, paused validation then transition, pending retirement, CANCEL in each state. Main's bind failure/publication sites are `driver:5060`, `:5065`, `:5098`, `:5103`. Name a control omitting the final locked state check; the paused-admission case must reject it. The composite Online/pending/CANCEL case below is missing. |
| 4, verdicts | §4.1:457–459/:480/:489: 16 reservations, JOIN 17 refused, accepted identities equal emitted verdicts, distinct LinkEnded; explicit dropped-event and double-fill controls must fail. |
| 5, USB | §4.1:491–508: normal/forced paths, stall/desync/missing completion, wrap, late event, retry refusal, failed stop/reset/dequeue/clear, quarantine/no-free probe and terminal pending retirement. Whole-TRB-zero and erase-after-failed-dequeue controls must fail. |

**Repair 1 — independent cancellation oracle.** The host model is described as a model of the table, so faithfully copying its Online CANCEL cell can make model and implementation agree on the wrong behavior. Add: A online → B pending → CANCEL before A's checkpoint → B wiped, B gets one cancelled verdict, A gets one LinkEnded, no radio operation for B. Reverse the admission/CANCEL ordering and verify that a genuinely later B may proceed. The control deliberately omits pending retirement only in Online and must fail. Add equivalent pending work to the Online unplug/terminal cells. This is the item-3 interleaving, not a demand for implementation-mirroring tests.

**Repair 2 — a successful USB fixture.** §4.1:491 sends a vendor request to `usb-kbd`, but :493 requires normal completion without Stop/Reset, while §2.5:283 classifies stall as forced retirement. Stock QEMU's HID control handler accepts standard/HID requests and stalls its default branch; it supplies no matching vendor handler. Thus the stated vendor-request input enters the stall leg, not the promised successful normal leg. Main distinguishes that result at `xhci:2584`–`:2595`. Use a supported canary-bearing control request through the same tracked-secret path for the normal leg, or name a test USB device that accepts the vendor request. Retain the rejected request for the stall leg. This conclusion is from source inspection, not a QEMU run. [QEMU HID control handler, inspected 2026-12-13](https://raw.githubusercontent.com/qemu/qemu/master/hw/usb/dev-hid.c).

The normal-completion fixture and Online cancellation oracle are the remaining test blockers. The reset/dequeue/chip-clear injections can remain test seams; their existence is proposed, not demonstrated. Main's separate SAE test (`kernel/src/test_harness.rs:19867`) is not evidence that either new QEMU scenario has passed.

## Readiness, prior art and execution

**A: ready for its own build dispatch.** §1.1–1.3 specifies the flag, feature-off comparison, pinned firmware input and device-independent five-case validator. Main currently stages optionally (`tools/xtask/src/main.rs:13594`–`:13607`) and validates only on cold bind (`driver:2015`, `:2034`), so the before-USB validator is a real necessary change. No radio or secret-page implementation is needed to build/test that validator. Firmware-bearing CI distribution still waits for the explicit decision in §7:553; that does not prevent validator development or the permitted non-CI path.

**B: not ready to dispatch verbatim from this revision.** Correct the Online pending-cancel action and its independent oracle, and specify an actually successful USB normal-completion fixture. Fill the omitted bind-finished/shared pending actions into the table while doing that. A corrected build dispatch can carry these precise amendments; another broad redesign is unnecessary. The remaining work is implementable against a scripted radio and real QEMU xHCI without a Lenovo blind run.

The secret-page mechanism remains a **separate prerequisite**, as §5:530 requires, for claiming the integrated WM-exit/freed-frame guarantee. Host model/guard/validator work can proceed independently; B's merge acceptance must include that prerequisite and the two new QEMU cells. The new syscall/lock security and outside-pair/concurrency reviews in §5 remain merge requirements. Syscall reservations are recorded on main in `Plans/PM-STATE.md:235`.

**Prior-art and trap requirements: PASS for section presence and supported provenance.** §6:537–549 retains dated project pins/licences and clearly marks the unverified iwd/hostap rows. Its upstream claims match relay 937's recorded independent reads; I did not repeat those upstream/firmware fetches. Locally checked vault guarded output at `userland/vault-core/src/lib.rs:58`, `:75`, `:126`–`:131`, and the Line caveats at `userland/neo-atrium/src/keys.rs:127`, `:151`, `:177`. §3.3:422–437 supplies traps and accurately separates arena confinement from hardware remapping (`kernel/src/drivers/dma_isolation_logic.rs:109`, `:150`). §5:528–535 requires the concurrency-bank read; relevant main entries are `docs/concurrency-pitfalls.md:58` (reuse/ABA), `:83` (mixed IF lock contexts), and `:156` (destruction under locks). The mailbox/cancellation defect above still needs containment despite those sections being present.

Ran fetch, standing-dispatch/queue/prior-RETURN reads, exact-commit range and full-note inspection, numbered main-source reads, exact-symbol searches, a QEMU upstream-source read, and RETURN whitespace/scope/public-path checks. Semantic-search health was unavailable; direct reads were used. **No build, host test, QEMU, hardware test, close gate or disk reclaim was run.** All test passes here describe specification coverage, not executed results. Only this RETURN is changed.

Cleanup: no throwaway checkout/worktree, downloaded artifact or build output was created for this relay; nothing removed, and pre-existing work was left alone.
