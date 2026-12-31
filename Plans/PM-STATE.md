<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# PM state: where everything stands right now

**Last updated:** 2026-12-07 00:15 UTC, `main` @ `4484d660a` (+ docs). The snapshot just below is current; sections
further down that predate it are history where they disagree.

## Snapshot 2026-12-07 00:15 UTC (read this before the older sections)

**Landing mode is still in force** (J.c., 2026-12-05; rule under "How the PM works"). No new code PRs, no branch runs;
seats do branch-only work and push at checkpoints. The PM lifts it when the queue is down to a few PRs or #158 lands.
On 12-06 the PM forgot the rule after a context reset and told seven seats to open PRs and fire runs; it retracted
before any started. Seat D had been idle *because* of the rule.

**Landed 12-06:** #194, #195 (tick limit 30→40 ms, recorded as weakened), #178 (OT-133), #168 (EHCI E1), #196 (WM
stack fix, `62fb5a160`), #172 (BE211 groundwork, `d99720b60`), #169 (EHCI E2, `e680e06bb`), #170 (EHCI E3,
`4484d660a`, stacked on #169). #150 closed as superseded (Seat L).

**Open PRs, in landing order (audit of all 40 open PRs, 2026-12-24 00:40 UTC; each checked against its review, its PR checks and a trial merge onto main):**
- **Landed from the audit, 2026-12-24 04:02 to 04:40 UTC:** #247 `ee706c9f2` and #248 `636a4dd43` (lend-hang fix, relay 881 cleared the exact heads), #242 `69c9cd731` (sak-lock build guard, relay 766), #237 `014939b41` (pointer-order check, relay 727), #243 `16f772396` (ordered checks, relay 728), #212 `0e2420cc1` (OT-129 rung 2a signer, relays 750 and 751). For the four rebased ones the PM confirmed the code diff has the same patch id as the cleared commit.
- **Cleared, but conflicts with main; the seat rebases, then its own run:** #215 (relay 926; `tools/xtask/src/main.rs`) and #235 K1 (`docs/BACKLOG.md`, `kernel/src/arch/x86_64/syscall.rs`), Seat D; #238 (`userland/neo-init/src/desktop_session.rs`) and the three stacked on it, #239, #240, #241; #209 (relay 876; stacked on #208); #219 (`Cargo.lock`); #230 (xtask); the audio stack #221, #222, #223, #224, #231 (xtask, `userland/libneo/src/lib.rs`), Seat O.
- **Test-weakening guard red; the PR body needs its Weakened section:** #232 (code has the same patch id as the cleared `f01201398`, relay 785), #208 (relays 799, 816), #220, #213 (also conflicts), #255 (also conflicts).
- **Merges clean and green, but the head differs from the cleared commit; the seat shows identity or it gets a narrow re-check:** #225 to #229 (OT-127, relay 691 cleared older commits), #216 (relay 807), #211 (relay 786).
- **Review not passed, or tests red:** #217 (relay 829, one docs fail), #218 (relay 927, changes requested), #246 (relay 883, clip attribution and licence), #233 (three shards red; relay 870), #210 (relay 836, three fails on the follow-on), #214 (relay 870 item 1; conflicts), #245 (product build red; conflicts), #260 (`login_windows_open_with_yield` fails 4 of 4; conflicts).

**Review box, 2026-12-24.** Relays 1021 to 1026 (queued 2026-12-23 19:16 UTC) have not returned; the last `codex/` push is 2026-12-13 16:45 UTC (relay 1020). Seat N, asked by J.c., cannot reach the box: no cloud session has a route to it. From `scripts/relay-runner.sh`: nothing restarts the runner after a reboot or a killed shell, and a relay that fails three tries is skipped for good. Either the runner has not run since 12-13, or it gave up on all six; its log says which. J.c. has the three commands to run. If the six were given up on, the PM re-queues them under new numbers.

**Cleared branches waiting for landing mode to lift (part C below, still accurate):** plus Seat K's AMD rehearsal
(`claude/ot123-amd-rehearsal` 86c89c7b6), Seat N's M1+GDN rebased (`claude/ot128-gdn-reserve` a0ae431f2, local QEMU
4/4 PASS, body on `claude/ot128-m1-pr-body` 25d0d7848), Seat L's FB present step 1 (`claude/fb-present-irq-window`).

**Seats now (all branch-only):** D N1 fetch shim; J #197 diagnosis; K the AMD x87 FXSAVE pointer leak (measured
scrub, fail closed, 80E3 photo is the verdict); L stall diagnosis; M the #184–#188 refresh, then I1 caps wiring
(stacked on #185); N sparse KV; O audio rebases; P #158 fix, #166; Q #115 + next PQ rung; R OT-132 slice 3b (VT-d
boot order, USB quiesce), stacked on Seat K's DMAR converge replayed onto main (K's `3d31e7d35` = `8d1aaffe9`
there). R's late-re-point refusal is test-relaxed when a scenario doesn't arm it: an explicit review item.

**PM decision 2026-12-07 (standing grants):** before check 4 turns standing grants on in image A, image A's kernel gains `neofs-dir-ops` (option a), with a size-budget check and an AAG on the added syscalls; the A/B-record alternative is not built. Measured (Seat L, main `8b1430c22`): kernel `.text` 1,612,101 to 1,642,549 bytes, +30,448, which is 9,328 over the `.text` ceiling of 1,633,221, so that PR must raise the ceiling; raising a size ceiling is J.c.'s call, asked 2026-12-07. A narrower build (unlink and rename only; mkdir_at and stat_at gated out) measures 1,635,317, +23,216, still 2,096 over the ceiling, so the question stands in a smaller form. An unmeasured further lever is a same-directory-only rename (a new kernel feature needing its own review). Until then image A keeps standing grants off and a revoke there fails closed.

**Defect on main found 2026-12-07 (relay 745):** `kernel/src/drivers/pci.rs` forms capability field offsets as `cap + N` with no bounds check (PM, MSI, MSI-X; reads and writes), so a capability header at `0xfc` panics or wraps into the header. Pre-existing. Also pre-existing (relay 747): the 16-bit config write helper writes the whole dword, so a COMMAND write echoes STATUS and clears its write-one-to-clear bits. Seat K fixes both on `claude/pci-cap-extent-check` as its own PR (the 16-bit write is commit `f2e5daba9`). Seat K's audit of all 50 config writes found two more of the class: PMCSR write-backs clear PME_Status (to fix in the same PR), and the EHCI legacy-handoff write echoes the BIOS-owned bit (its own branch after, needing a true 8-bit write).

**Hardening item (relay 752, Seat K):** `acpi/power_logic.rs` accepts a firmware SystemIO register at ports 0xCFC to 0xCFF, which alias the PCI config-data port, so a generic ACPI write there is an uncounted config write. Decided 2026-12-07 on Seat K's read: validation refuses a SystemIO register in 0xCF8 to 0xCFF except a one-byte register at 0xCF9 (the reset-control port real firmware names); Seat K builds it as its own small branch after the PCI fix.

**OT-129 rung 2b plan cleared 2026-12-07 (relay 758):** `claude/ot129-pq-2b-think` at `84da3c94f` is cleared for the record-format freeze. Decisions on record: the anchor version comes from the signed release manifest; verification runs in the kernel (about 92 KB of code) on a dedicated worker with a 192 KiB stack and a guard page, since a verify needs about 93 KiB and a kernel thread has 32 KiB.

**WM design cleared 2026-12-07 (relay 753):** Seat J's H2 (apps are served but nothing user-visible or granting happens while Home is in front) and H6 (probe the SAK wait once; no tick; no keyboard lock where the kernel cannot deliver it) at `claude/wm-park-notes` `0035598f5`. Code follows the park rule, each as its own reviewed change.

**The stall, state of record (Seat L, 2026-12-07):** seen twice early in the session with heavy compiler jobs in another tree; not reproduced in runs 4, 5 and 9 to 15; the repro series is stopped. `docs/NOTE-2026-12-07-tick-stall.md` on `claude/tick-gap-witness` `c9c721706` records it, and `tools/stall-diag/` there classifies the next occurrence (guest or host) in one run. Next on that lane: a fix THINK for long interrupts-off syscall bodies, as its own item.

**Boot stack (Seat Q, 2026-12-07):** the kernel makes no stack-size request of the bootloader, so the boot thread runs on the bootloader's default stack (believed 64 KiB, unverified). Nothing verifies on it today; an explicit request is a one-line follow-up.

**Second defect on main from the #197 area, confirmed 2026-12-07 (Seat J):** a stale front after Arthur's Yield. If the WM's turn switches to another app before it reads Arthur's Yield, Home is shown and on resume the keys go to Arthur while the other app is still recorded as front, so his answers are not presented. Reproduced on main. Fix on `claude/wm-yield-front` (Arthur is made front at the Yield), as its own PR.

**PR #206's head run:** Build Checks is red only on the identity check of a stale docs copy (fixed on main by `f17396a4e`); Seat J rebases onto main (code tree unchanged).

**Landing run on main, 2026-12-07 04:20 (PM error and a finding):** #158's landing run 47735067681 had seven of eight QEMU shards green; shard 6 ran past 115 minutes against a usual 61 to 74. The PM cancelled it as stuck. It was not stuck: `login_arthur_permission` had timed out at 900 s three attempts running and passed on the fourth, and the shard was within a few scenarios of finishing. The re-run of that shard (attempt 2) is in progress; the landing chain script hit its two-hour limit and is not running, so #166, #200 to #205, #193, #206 and #207 are fired by hand after #158 lands. Lesson: a slow shard is not a hung shard; a scenario with a 900 s budget and four attempts can add 45 minutes on its own; do not cancel before the job's own limit unless the log shows no progress, and a running job's log cannot be read.

**Finding from that run (with Seats L and J, urgent):** `login_arthur_permission` hung at the same step three times on a GitHub runner on main's code: after `PERMISSION refused reason=undelivered` under the lock, Arthur never prints his `status=31` line. Same step each time and not the report-slots signature, so probably not the host stall; suspected to be another work-pending park with no wake, from #197. Until it is fixed this scenario can add 45 minutes to a landing run or redden it. **Seat L's first finding (04:30), which corrects the PM's guess:** it is not #197 or the park code (this scenario's WM is built without the windows feature). It is the scenario's own lend-delay leg: Arthur holds 3.5 s inside the WM's 5 s lend bound, leaving 1.5 s of slack; on a slow runner the lend times out (`refused reason=undelivered`) and then Arthur blocks forever in an unbounded receive for a decision byte the WM will never send. Two defects: the leg's timing depends on the runner, and a lend that times out after the offer leaves the protocol out of step (Arthur hangs; his late reply sits in the WM's queue). Seat L fixes both: Arthur's waits after the hold are bounded, the WM discards the late byte, and the leg's lock lands deterministically.

**Defect on main, confirmed 2026-12-07 (relay 772): networking in the shipped image is not capability-gated.** Image A's kernel is built without the dial-capability feature, so the socket create, connect and resolve syscalls are open to every process there; nothing confines a process's network access by capability. Pre-existing design state, not a regression. Seat D scopes turning the feature on in image A (who must hold a dial capability, what breaks, size) as its own item ahead of the browser slice. Told J.c. 2026-12-07. Seat D's read (file:line in its note, section 8): not exploitable by code that ships today, since the only shipped caller that dials is compiled out of image A's Arthur and every other caller is under a test feature; the gap is that the kernel would not stop a process that tried. **Scope, from Seat D (04:48):** wider than loopback. Image A carries the RTL8125 driver and runs DHCP at boot, so on a machine with that card the ungated syscalls reach the LAN and the internet for any process. No shipped code calls them. The fix is one line (add the dial-capability feature to the product kernel feature list, which makes the six legacy socket syscalls return ENOSYS); nothing shipped uses the network from user space. Seat D is finishing the scoping note with sizes; it then goes to review and lands as a fix for a defect on main.

**PM decisions 2026-12-07 (browser N2, Seat D):** the WM grants the broker its dial capability over a bootstrap channel (no GRANT on the child; the WM keeps the revocation parent). Kernel change K1 goes first, as its own reviewed change: sockets made by `SYS_NET_DIAL` become children of the dial capability and carry GRANT only if it does (today they have full rights and survive a revoke). N2 itself is scenario-only and uses the WM-polls-and-revokes lifetime, a one-turn window under a fixture-only scope; the capability-tied-to-process syscall (K2) gets its own THINK and is required before any slice ships networking in an image. By-kind grant refusals for the dial capability on every transfer path are a separate kernel item, Seat D's. PR #115's head is now `361d08921` (run 47746952467); watch `mem_quota`, which was red on its old head.

**PM ruling 2026-12-07 (CCP TRNG):** the AMD CCP source is additive only: the existing seed decision must succeed first and the CCP's words are mixed in on top; it never seeds alone. Letting it seed alone is an option for J.c. only (it would need a raw-word capture on the 80E3 and an SP 800-90B assessment); not built.

**PM ruling, OT-129 rung 2b.1 (relay 783, 2026-12-07): a key rotation is accepted only together with a release.** Plan 4.5 said a rotation with no release is stored as pending; the code has no way to do that, and I'm keeping the code. A rotation-only update is refused and the device stays as it was. Reason: it removes a state (pending with no placed or trial slot) that nothing needs, since whoever can sign a rotation can sign a release under it. Seat Q amends plan 4.5 to say so, records rule 6 (a record always has a good slot) in the plan and the layout note, and retires the stale test name. The byte layout is unchanged and cleared for 2b.1a; the store's pure rule and the prior-art read on rollback indexes both come before the format freeze.

**What the EHCI cut retires (OT-132 D6, from Seat R, 2026-12-07).** Scope: a boot where VT-d is being enabled. E11: the deferred bind behind the fence (`ehci::init_after_iommu`), the DEFERRED list, the `usb_ehci_vtd` fenced-read, out-of-arena-fault and bus-master-until-fence legs, and the `usb_ehci_vtd_nofence` control are retired; clearing bus mastering first now runs in `iommu::withhold_ehci`. E12: the rule that an RMRR scoped to an EHCI is never mapped and the controller runs only after a confirmed handoff, and its laptop acceptance item, are retired; the RMRR scope parse stays. E13: a stuck companion no longer refuses the EHCI, it is reported uncontained on its own line; every UHCI and OHCI function is cleared before VT-d and blocked after. Unchanged: EHCI on a machine with no IOMMU, or one never driven from the start (the 80E3, the AMD laptop). The pure handoff and quiesce logic and its host tests are kept for the revisit. Not settled: relay 788's finding that the firmware still owns a withheld controller; round 4 is with Seat R.

**Defect on main, found 2026-12-07 (relay 795): closing a TCP socket tells the peer nothing.** `SYS_SOCKET_CLOSE` and the last-handle release call `close_connection`, which marks the connection closed and removes the local entry but queues neither FIN nor RST (`kernel/src/net/tcp.rs` near 413 and 754-766); accepted connections dropped when a listener closes go the same way. The peer can stay established for good. It is a teardown and remote-resource defect, not a memory-safety one, and nothing in the shipped image opens a socket from user space. Fix on its own branch after Seat D's image A fix: an ordinary close sends FIN (or RST where data is unread), with a loopback scenario where the peer sees the close. **Scoped by Seat D (`backup/tcp-close-fin` `312adce26`, a THINK, not built):** the FIN state machine already exists and only the last-handle close skips it; the closed connection stays as a bounded orphan (a deadline, then RST; at most 64, beyond which a close sends RST). **PM decision D1: exit and kill send the same as an explicit close (FIN, or RST on unread data), as Linux and the BSDs do; revokes and refused installs stay RST.** It builds after K1, when the usage hold lifts, with a design read first.

**Defect on main, found by Seat K and confirmed by the PM 2026-12-07: the EHCI BIOS handoff trusts the capability pointer.** `legacy_handoff` in `kernel/src/drivers/usb/ehci.rs` (601-634) follows the extended-capability pointer with no alignment check and no upper bound, and computes `offset + LEGCTLSTS_OFFSET` in a `u8`: a pointer of 0xfc or above overflows (a panic in a checked build; in release it wraps to 0x00 and writes 0xe0000000 over the vendor and device ID dword). It also read-modify-writes the whole USBLEGSUP dword, which writes the BIOS semaphore back. It needs a controller whose capability list is malformed, so it is a robustness defect, the same class as the PCI capability fix. Owner: Seat K, on its own branch after the PCI PR is open: use the bounded `find_legacy_cap` walk (aligned, 0x40 or above, at most 0xf8, eight bytes fit) and a byte-wide write of the OS-owned byte. The byte-write rule for Seat R's `pci::config_write8`, from Seat K: select the dword, one 8-bit write to the data port plus `offset & 3`, no read-modify-write, and the caller proves the offset is in extent.

**PM ruling, audio capture cell (Seat O's chase, 2026-12-07; to build when the usage hold lifts).** Measured on `audio_hda_bringup_capture` at four CPUs, interleaved under the same load: capture overruns in 12 of 138 runs at the head against 20 of 137 before the round, both rising with machine load; one lost playback lap in 138 at the head (exactly one ring lap short). Accepted, both as stricter-in-kind changes, not removals: (1) the cell checks that capture recovers correctly: restarts at most a printed bound, every read completed, the overrun and discontinuity counters equal the restarts, canary and ordering clean; a run over the bound still fails. Zero overruns depends on how the runner schedules the emulator's timer and is not a property of the code. (2) Playback: the refused START after a lost lap is correct; the bring-up loop retries a repeat that lost a lap once, printed, and the driver logs one line on its lap-lost path so the case names itself. Each change needs a control showing the cell still fails on a real fault (a dropped read; a counter that does not match), and a cross-family read.

**PR #208 is open (2026-12-07 05:37): Seat K's PCI capability fix for the defect on main**, head `925080c87` on `claude/pci-cap-extent-rebased`. The PM checked its kernel, userland, tools and Cargo trees are identical to the reviewed `claude/pci-cap-extent-check` at `8cd7b5fbe`; the code cleared in relay 799 and the two test-only commits since are out as relay 816. It joins the landing order after #115.

**#158 LANDED 2026-12-07 05:41 UTC as `88257fc0b`** (landing run 47735067681, second attempt of shard 6, green). Shared full batches are now on main. The landing chain for the rest runs one after another, detached (`scratchpad/chain2.sh`, log `chain2.log`): #166, #200, #201-204 as one batch, #205, #193, #206, #207, #115. #208 (PCI fix) joins when relay 816 clears. **Landing mode's lift condition is met, but the usage hold governs what opens next:** cleared branches on the finish-line list open as PRs a few at a time as this queue drains, fixes for defects on main first (the stale-front fix after #206, the image A networking fix when relays 800 and 801 clear, the lend-hang fix when 811 and 812 clear, the EHCI handoff fix when 818 clears).

**The Lenovo G50-45 (80E3) has arrived (J.c., 2026-12-13).** Every PR the runbook lists for the first run is on main (#139 to #145, #163, #168 to #171). The runbook is `docs/runbook-baremetal-lenovo-80e3.md`: no serial port, so photos of the screen are the evidence; the first boot writes nothing to the internal disk (the write guard is on); the stick goes in the USB 3.0 socket. What is missing is a run image J.c. can download: the runbook has him build it on his PC, which the standing rule avoids. Seat K adds a CI workflow that builds the Lenovo run image (`cargo xtask iso --with-model … --usb-ehci`) as a downloadable artifact with its commit and SHA-256, and updates the runbook; first-run photos go to Seat K to read against the trap bank. **As received (the seller's sheet, from J.c.; the serial number is deliberately not recorded here):** A8-6410, 6 GB, 1366x768, Conexant CX20751/2 audio, Ethernet, Wi-Fi and Bluetooth all match the knowledge pack. Two facts differ from what the runbook assumed: the internal disk is a 1 TB spinning hard disk (ST1000LM024, health pass) with **no operating system on it**, where the runbook assumed Windows and a partition table that the write guard keys on; and the battery is at 78% health and arrived at 14% charge, so runs are on mains power. Seat K states what the write guard does with a disk that has no partition table before the first boot. Acceptance milestones this machine can prove: first boot to the desktop on AMD, the jitter seed path, PS/2 keyboard and touchpad, EHCI on silicon, the no-IOMMU notice, HDA audio, later the installer and the CCP raw-word capture.

**Decided by J.c., 2026-12-13:** (a) **the anti-rollback floor reset is accepted**, as relay 824 conditioned it: ordering becomes release key version then sequence; at mark-good under a root-authorised higher release key version the sequence floor becomes the newly good release's own sequence; and the three required changes go in with it (admission compares sequences within a key version; rule 5 likewise, per slot; the minimum-installed-sequence bound gets a stated meaning across a key change, zero on the release that crosses). `check_step` rule 2: the policy epoch never falls, and within an unchanged release key version the sequence floor never falls. Seat Q builds it on rung 2b.1 with a narrow cross-family re-check. (b) He deleted the reviewer branch `codex/by-kind-refusals-recheck-jarvis` himself; main's copy of that RETURN is the redacted one. (c) **The one-way NeoFS format change for the trust-record store is accepted** (J.c.: nothing is installed or released yet, so there are no older installs to break). PM conditions carried into the design: fresh installs only, and a kernel that meets a volume it cannot read because of a newer object kind says so ("installed by a newer release") instead of reading as empty. The design's four open points from relay 827 still close before the format is frozen.

**Direction from J.c., 2026-12-11 (while paused; nothing started): match the feature set Canonical announced for Ubuntu's AI plan, on our own kernel, not on Ubuntu.** The PM's comparison: local-first inference, scoped agent permissions, audit and opt-in are already our design. Two gaps: (1) speech in and out as the first "AI inside existing tools" feature (depends on audio capture R3 and R3B landing, then a speech-to-text and a text-to-speech lane, each with a prior-art survey; the voice decisions are still J.c.'s); (2) per-hardware model delivery (which model build goes to which machine: depends on the tier picker T0a to T0c and on GPU inference on real hardware, the deepest piece, many build-and-test cycles). When work resumes this sets the order after the landing queue: audio, then speech, then model delivery; each opens with a THINK. No invariant changes.

**Latent defect on main, named by Seat D 2026-12-13 (not exploitable in any image today): the module lookup matches by suffix.** The kernel loads the first boot module whose path ends in the requested name, and the installer inheritance gate authorises by the requested string, so a second module staged at a path ending in `/neo-shell` could inherit the installer. No image stages such a collision and only init reaches the gate. Fix, on its own branch ahead of the holder rule: an exact `/modules/neo-<name>` lookup and a host test over every staged image (product and every scenario) that no two staged paths collide. Owner: Seat D, after its K2 item. Relay 837 is asked to confirm it.

**Test-harness timing hazard on main, traced by Seat Q 2026-12-13 (not a leak).** The frame audit after neo-init exits reads the frame count once; virtio-blk's DMA buffers for block requests still in flight (a header frame, a status frame and a data frame each) are counted, so a scenario whose userland leaves NeoFS blocks dirty at exit can fail with a "frame leak" panic that is not one. Measured over three runs: the excess (3, 1, 3 frames) equalled the driver's live DMA buffers each time, never passed 3, and returned to baseline with no drain. Not shown for any device but virtio-blk. PM decision: the audit waits for the block layer to be idle (bounded) before it reads the count, which keeps the audit exact; Seat Q builds it on its own branch with a scenario that leaves dirty blocks at exit. Note on the branch `claude/ot129-pq-2b-1a` at `5fc9609c6`. **PR #212 open: OT-129 rung 2a (the signer), head `154b93d15`**, host-only, a rebase of the cleared commits; it replaces #198.

**PM decision, interface I3b (2026-12-13, J.c. told and may overrule):** the light's thread ends at the window Arthur's current turn opened most recently, as a labelled stand-in for the window he is working in; it switches to the window of his last logged action once Seat L's action records name the window an action touched. **PR #233 open: the exact module lookup** (the latent defect on main), head `72684e60b`. **Audio PRs open (2026-12-13), a stack to land in this order:** #221 R1B `9b0460006` (26 commits, not on main before), #222 R2A with the play-race fix `bb0866e20`, #223 R3 `e2908c8f9`, #224 R3B `1635ffcca` (relay 845's two points still open), #231 the capture-cell change `86d92ddd9` (review 856 out); and #232 R4A `7337c216d` by itself on main. **PR #234 is the Lenovo run-image workflow** (head `3152c44ad`, review 855 out); when it lands the PM dispatches it on main and gives J.c. the artifact link. **The interface stack is now PRs #225 to #230** (replacing #200 to #205, which are closed with pointers): #225 `d1a68ac98` and #230 `81624d626` land alone; #226 `d3d4d2184`, #227 `32eee7c1a`, #228 `84910d894` and #229 `8f5dc5aa5` land as one batch. All cleared by relay 691; the rebase resolutions were mechanical. **CI capacity is the binding constraint (2026-12-13 05:07):** six runs in progress and eleven queued, almost all PR runs from the PRs opened since the resume; a landing run joins the same queue. Each PR needs its own full run and then a landing run. Seats are told not to dispatch extra full runs; K1's first boots use one bisect-leg job on a draft PR. **PR #219 open: rung 2b.0 with its guard**, head `f101665ba`, stacked on #212; the reviewed commits rebased plus one SPDX header the close-gate required. **PRs #218 (C0 perf probe, head `2a4396f63`) and #220 (G1 probe, head `97777e972`) open**, both rebases of cleared commits with no code change, both full-alone. **The interface stack #200 to #205 is rebased** (all conflicts mechanical, two additions side by side in each; no line of Seat M's changed); the seat cannot force-push, so it opens six replacement PRs from `claude/ot127-r3-pr…` and closes the old ones with pointers. **PR #216 open: the landing board and the unbanked-returns script** (both cleared by relay 807), head `6f61fb9ff`. **PRs #214 and #215 open (2026-12-13):** #214 the by-kind refusals as one list, head `66a548677` (cleared by relays 796 + 815); #215 the image A networking fix, head `7c5fc7650` (relays 821 + 822; the CI feature-list commit is out as relay 834). #211 is Seat P's close-gate feature lint. Each lands alone when its PR run is green.

**PR #213 open (2026-12-13): the tier picker's T0a and T0b**, head `62cc07818`, cleared by relays 777, 778, 792 and 808; rebased with two mechanical conflicts in the gate plan's path lists; SMP core, so it lands alone once its PR run is green.

**RESUMED by J.c., 2026-12-13 ("resume everything"): the pause and the usage hold are both lifted.** #193 landed as `751ac0f4a` from its finished run; the chain is running again (`scratchpad/chain6.sh`): #206, #207, #115, #208, #209, #210. #208's own PR run failed in shard 6 on a container image pull (infra) and was re-fired. No review returned during the pause: the runner had given up on relays 800, 801, 803, 806 and 812 (four of them DeepSeek), so they are re-queued to Codex reviewers as 821 to 825. A stale checkout in the landing folder made the first #193 attempt fail; `land-stack.sh` and `land-batch.sh` now check out main before the landing check.

*(Record of the pause follows.)* **PAUSED by J.c., 2026-12-07 07:30 UTC.** State at the pause: the landing chain is stopped (no script is running); #193's landing run 47767457885 was in progress on GitHub and will finish on its own, and it can be landed from that run with `scratchpad/land-stack.sh 193:47767457885` if main has moved by docs only. Still to land after it, in order: #206, #207, #115, #208, #209, #210 (each trial-merged clean at 06:54; #208 to #210 need their own PR runs green: 47757352374, 47761772594, 47765973558). Seats L and M were mid-task (L: the lend-hang fix's last item from relay 820; M: rebasing #200 to #205 onto main) and were told to push what is complete and stop; every other seat was already stopped. The three-hourly check is disabled (`trig_01Pf1e7hLSMPSbKNjihMFunp`; re-enable on resume). The review sweep is stopped; reviews on the box keep returning to their branches and are banked on resume (`scratchpad/unbanked.sh`). Relays still out: 800, 801, 803, 806, 812. Waiting on J.c.: whether to delete the reviewer branch `codex/by-kind-refusals-recheck-jarvis` (it holds a path with a personal detail; main's copy is redacted), and the anti-rollback floor reset question once relay 806 is back. To resume: re-enable the check, run the sweep, restart the chain from #193's run, then message L and M.

**Landing chain, 2026-12-07 06:54:** #166 landed as `2b6bbdd2a`. #200's batch failed at its plan: #200 to #205 (Seat M's OT-127 stack) no longer merge onto main (`userland/neo-atrium/Cargo.toml`, `lib.rs`, `scene.rs`; #205 also `tools/xtask/src/main.rs` and `desktop_session.rs`). The PM checked every other open PR with a trial merge: #193, #206, #207, #115, #208, #209 and #210 are clean, and land in that order (`scratchpad/chain5.sh`, log `chain5.log`). The OT-127 stack rejoins when Seat M has rebased it and its PR runs are green.

**USAGE HOLD, LIFTED 2026-12-13 (kept as a record).** **J.c., 05:20: no extra usage will be bought, so the hold stands until the weekly reset or his word.** J.c. showed the account at 65% of the week's allowance with days to the reset, on pace to run out the same afternoon. Until he says otherwise: only landing-path work runs. Seat L finishes the lend-hang fix; Seat J the one-commit H6 fix; Seats N, Q, P and D each finish the one or two commits named in their hold message and stop; Seats K, M, O and R are stopped (K opens the PCI PR when relay 799 clears, D the image A PR when 800 and 801 clear). Seats send a message only when a range is ready. The PM stops answering every seat message one at a time: it batches, and reports to J.c. only for a landing, a decision, or a problem. The idle-seat check runs every three hours, not hourly. Reviews on the box are a different allowance and keep running. Deferred until the hold lifts: K1 r3, the holder-rule r3, K2, the silent-close fix, N2, OT-132 round 4, T0c, 2b.1a's THINK and 2b.2, the overrun chase, R3B follow-ups, H2, revoke round 3, the MSI-X branch.

**Reviews clean up after themselves (J.c., 2026-12-07).** **Measured by relay 798:** the box's 227 GiB root had 854 MiB free; the reclaim took it to 47 GiB free by removing 29 clean review worktrees and three build directories. Still to clean when their reviewers are idle: the `workers/dexter` build directory (11 GiB, in a checkout with an untracked folder) and the Atlas, Chad and Jarvis trees. The review box ran down to under 1 GiB free because no review removed its throwaway checkouts or build output and the runner never cleans. The standing review dispatch now makes cleanup step 6 of every relay, relay 798 measures and reclaims what is safe, and the runner gets an automatic cleanup after each relay (Seat P, branch `backup/relay-runner-cleanup`). The PM checks each RETURN's last line for what was removed.

**Relay lines now point at `Plans/DISPATCH-standing-review-relay.md` (from relay 786):** the task is the queue line; the standing file carries the rules common to every review. Reviewers had been reporting, relay after relay, that the dispatch path named an unrelated older dispatch.

**DEFECT, write guard (relay 892, 2026-12-13; J.c. told).** The reviewer of Seat Q's two-line guard change found, and states it holds for type 1 on main too: (a) a sealed NeoFS superblock that survives on a disk is enough to arm a write claim, with nothing checking that a live volume is behind it; (b) a recognised primary superblock at byte zero bypasses partition-table inspection, so a disk that also carries a valid GPT with foreign partitions is reported as `table=none` and writes to the GPT header and the foreign partition are permitted; (c) the same recognition lets a separate log-sink marker elsewhere on the disk arm. Each needs a complete, checksummed superblock of ours on the disk, so foreign or random data does not trigger it; the exposure is a disk that once held our file system and was later repartitioned without wiping the first sector. PM actions: the type-2 guard lines do not land; Seat Q writes a THINK to tighten the guard (a valid partition table with foreign entries must win over a whole-disk superblock claim; a claim needs more than a lone surviving superblock); no guard change lands without J.c.'s word. **Exposure today: none (J.c., 2026-12-13: "We have never written our OS to anything").** No disk J.c. owns carries a NeoFS superblock, so nothing can trigger it now. It must be fixed before the first install or any release. The PM hedged on this to J.c. when the answer was already in this file; do not ask him again whether a disk of his holds our file system. The older OptiPlex runbook's description of an internal NVMe with a NeoFS model volume and a log area is to be checked and corrected as stale.

**Relays:** next number is **1021** (#257 head `1375a66ef` (kill path records its cause in atomics; the two commits after `562d55099` cleared by PM read, not cross-family) run 49141747221; #258 head `d981d9a0c` (docs-only on top of the reviewed `fdaf02dc4`, code trees identical, pitfall note added) run 49141785028; both appended to the chain after #256, #251; then rebuild the Lenovo image; #249 did NOT land: it no longer merges onto main (one conflict, `docs/BACKLOG.md`, the backlog rows); on resume Seat N merges main into #249 keeping rows in number order, then it rejoins the chain; chain now (log chain17.log) lands #256 then #251, then #257 and #258 when Seat K has pushed their small fixes; #244 LANDED as `3512bdcf3` (by hand: the chain was stuck polling after the container restart); chain restarted (log chain16.log) with 249, 256, 251; returned: 1018 EHCI summary one fail (later controller death still says driven); 1020 arena fix memory-safe, pitfall table owed in repo; 1019 K1 banked unread; Seat K woken for those two small fixes only; relay 1020 = DMA arena below 4 GiB `5a99b4540..fdaf02dc4` (Seat K, Monday path, core review); PR #257 = EHCI summary truth, head `0da8c5555`, run 49134368532, in chain15 after #251, lands only if relay 1018 passes; Seat O paused: re-arm fix built at `claude/ot126-hda-rearm-race` `a96f0e50b` (review of `5b1c44ea0..a96f0e50b` owed), codec-identity redesign note at `4816d4a56` (design review owed), deferred-log PR held; relay 1019 = #235 K1 `8318ad6c2..b12528b7d` narrow re-check; #235 head `b12528b7d`, CI run 49131733941 (the superseded run on `9150d18d4` cancelled by the PM); Seat M combined branch reassembled as `claude/ot127-interface-combined` @ `fe61d97c3` (no grants view; needs a light check then PR; view on `claude/ot127-grants-view`); relay 1018 = EHCI summary truth `562d55099` (Seat K, Monday path; PM read it: small and as described); PAUSE ordered by J.c. 2026-12-13 ~16:00 UTC: the account is at 91% of its usage limit. Seats D J L M N O P Q R told at 16:14 to push everything, send one status line and stop; Seat K keeps working on Monday only (honest EHCI summary line, DMA arena below 4 GiB, what we know of the 80E3 USB controllers). Hourly check trigger DISABLED. Landing chain15 cut to #244, #249, #256, #251 (the rest of the order is kept in scratchpad chain15.items.full: 236 238 250 252 253 254 255 208 209 210 211 217 216 212 214 220 213 231); after #251 lands rebuild the Lenovo image, then stop. On resume: re-enable the hourly trigger, run unbanked.sh, restart the chain from chain15.items.full, and send each seat its held work (Q: stack swap then write-guard build; R: secret-pages build, firmware workflow design, scan-stack PR; P: retry-visibility PR, kind-check PR; L: B-22 PR, primitive round 3; M: reassembled combined branch; N: B-17 fixes; O: re-arm build, codec-identity redesign note; J: print-sites test fixes, B0 PR after #250; D: #235 one push with merge of main; K: B-23 split, boot-check PR); J.c. DECIDED 2026-12-13 ~16:00 UTC, his words: "Yes to the firmware, and take all seven recommendations". (a) The CI-built public Lenovo image MAY include the MediaTek MT7601U firmware file, unmodified, with its licence file. (b) Write-guard design: the recommended option on all seven decisions of section 11 at `0d061133f` (1A, 2A, 3A, 4A, 5A, 6A, 7a adopt, 7b A, 7c A); Seat Q builds per the note section 12; the finished guard PR still goes to J.c. before it lands; MONDAY FINDING (Seat K emulator check of the Lenovo image at `911ddb645`, own rebuild, not the artifact): boots, wired lease on xHCI, Home at 105 s; but at 6 GB the DMA arena lands above 4 GiB so the 32-bit EHCI is NOT driven (trap E6) and the usb-summary still prints it as driven; at 3 GB EHCI runs. Seat K builds (1) honest summary line, (2) arena below 4 GiB when usb-ehci is built (core, Sol-high review). Told J.c. 16:00 UTC; CLEARED by PM read against the rulings: retry visibility at `926d96ed3` (relays 990, 1004, 1012; Seat P opens its PR now) and the handle-kind check at `44fb9fdce` (relays 996, 1013; PR after the syscall-closure PR, which waits for #210); B-23 split ruled: PR 1 = unconditional USB control-wait identity + command owner + slot generation (fixes three latent races on main); PR 2 = recovery feature gated so off equals PR 1 byte for byte; chain15 order now 244, 249, 256, 251, then 236 238 250 252 253 254 255 and the older ten, 231 last; returned: 1017 K1 passes by source, B-27 wording to fix, four-CPU CI pass still owed; 1016 print-sites: controls that do not discriminate; 1015 USB halt-recovery build FAIL (F1-F4); LENOVO RUN IMAGE BUILT: run 49127827114 on main `911ddb645`, artifact `lenovo-run-image-911ddb6458023900445144ff9a993b9b426f2585` (id 16682565546), ISO SHA-256 `c18748564b40f2ed620b3e7cdaaeeefd7a6fff459d10dc17f8939ddbb7635457`, ISO bytes 831668224; link given to J.c. 15:40 UTC with Seat K emulator check pending; rebuild after #256 lands; PR #256 = net-summary ep_errors, head `d1e4c9ae6`, PR run 49127847126, in chain15 third (after #244, #249) so Monday image can be rebuilt with it; Seat O: re-arm note CLEARED at `5b1c44ea0` (PM read against relay 1007), build released; codec-identity check: PM accepts the redesign (single-threaded direct-call check, window protocol removed), one-page note then one review; #234 LANDED as `911ddb645` (landed by hand: the scan stop was three synthetic fixtures in the privacy test, accepted); Lenovo run-image build run 49127827114 on `911ddb645`; landing chain15 (pid 2789, items in scratchpad chain15.items): 244 249 236 238 250 251 252 253 254 255 then 208 209 210 211 217 216 212 214 220 213 231; Monday checklist cherry-picked to main; returned: 1014 B-17 build FAIL: token exhaustion panics the new waiter (needs a fallible park with a counted yield fallback), inventory + pitfall table; relay 1017 = #235 K1 `b1d1d89af..8318ad6c2` (checked close, test-side loopback pump, T6d control; 15/15 local); relay 1016 = print-sites build `2e1bdf12d..e2f368895` (Seat J, stacked on B0); relay 1015 = USB halt-recovery build `5e1e8f074..33e73d880` (Seat K; feature-off product text +5,312 B to be explained; feature on would exceed image A ceiling by 19,584 B, so it stays off there; not in Monday image); returned: 1013 kind check: PM rules the `when=` name is an attested annotation, reported as such, and the scrutinee-scan fix must be only-stricter or come out; relay 1014 = B-17 boot-wait build `79404d038..6cabfb5da` (Seat N, stacked on #249); returned: 1010 ep_errors CLEAR at `6e5e3353c` (PR after #234 lands); 1012 retry visibility: PM accepts the stated host-error/host-assertion ambiguity, documented and pinned, then clear; 1011 combined interface: merge and panel cut pass, grants view FAILS (stub data, no revoke, SAK escape swallowed): PM rules the combined PR lands WITHOUT the grants-view WM commits; relay 1012 = retry visibility r3 `634936742..22c56460d`; relay 1013 = handle-kind check r2 `eec2e928b..68427b42f` (both Seat P); #235: Seat D holds one push: the checked-close fix `2582899d1` plus a test-only loopback pump in the lineage seam, after five local passes of each of the three scenarios; the peer-view fields raced the 1 s loopback pump; B-27 claimed; SECRET PAGES DESIGN CLEARED for build at `beb205ddb` (PM read of the wording commit against relay 1003; seven review rounds, relays 972, 980, 987, 995 and 1003); #251 PR run green; returned: 1009 2b.3 r6 READY for build (Seat Q starts the stack swap); 1006 Wi-Fi replay CLEAR; 1005 B-22 no defect, one measurement owed, then PR; 1007 re-arm note: bank table + consequence wording; 1008 codec identity r3 still open on 2-5; PR #255 = MT7601U dongle section A, head `86c9b7f44`, PR run 49123208840, in chain14 (order: 251, 252, 253, 254, 255); relay 1011 = combined interface branch unreviewed parts (grants view, merge, panel cut) at `91bac6270` (Seat M); PR #254 = drag-perf verdict (200 ms), head `98ef2e49e`, PR run 49122211391, in chain14; serial B0 CLEARED at `2e1bdf12d` (PM read of the docs commit + CPUID line against relay 994), PR after #250 lands; relay 1010 = ep_errors fixes `f56a8fe7b..6e5e3353c` (Seat K; #234 own line reaches 179 cols only at maximum counts; fixed by this commit, which lands after #234); B-23 build rebased as `claude/usb-halt-recovery-r1`; relay 1009 = 2b.3 r6 `9aca03f8b..ee4386453` (Seat Q; first-half build merged with main at `3bcee89b2`, no conflict with #115, three scenarios pass); PM ERROR found 14:45 UTC: relays 928, 929 and 938 were recorded here as out but their lines never reached RELAY-QUEUE, so they were never run; re-queued as 1006 (Wi-Fi replay `5fe3e5515..9be3561b1`), 1007 (HDA re-arm race note `b926c610b`) and 1008 (codec identity r3 `9c4189bca..0b6a8b20e`); relay 1005 = B-22 loader fix `8cefdfde8..22db7b677` (Seat L); Seat L correction for the primitive round 3: the nm size inventory was valid (1,381 symbols), only a first disassembly parse was empty and was fixed before recording; lapic_timer_tick_x2apic fails locally because the seat has QEMU 8.2.2, CI builds 10.2.3; returned: 1003 secret pages contract matches, two sentences to reconcile (PM reads the fix); 1002 #235 FAIL: listener close checked after a deliberate revoke; 1004 retry visibility: guest verdict must win over a host error; 999 primitive r2 FAIL: F6/F3/disassembly evidence; relay 1004 = retry visibility fixes `75d2afa09..2c4d7112e` (Seat P); relay 1003 = secret pages r7 `42cc741c0..fc67055ae` (contract only); returned: 998 dongle section A CLEARED at `b54b5afb8`; 1000 MAP_REGION note r2.1 CLEARED (build after B-22 + primitive land); 1001 drag-perf PASS (PM: worst-frame 200 ms); 994 B0 build passes, bank row owed (CP-125 claimed by J); 996 kind check: scope fix; 997 2b.3 r5: F1/F4 reopen because #115 changed main; relay 1002 = #235 K1 three commits `d5000293e..b1d1d89af` (Seat D; PR run on the new head is the first real run of the 4-CPU lineage scenario); PR #253 = mem_quota settle, head `2161f1950`, PR run 49119296311, in chain14 after #252; #234 landing run 49119042031 fired 14:03; relay 1001 = drag-perf verdict `1fbd27834` (Seat M, loosens the worst-frame bound); relay 999 = IRQ-window primitive fixes `ecedee29b..e9d99bd25` (Seat L); relay 1000 = MAP_REGION note r2.1 `05f9fc791`; #115 LANDED as `8cefdfde8`; chain13 running (#234 next); returned: 993 ep_errors three fixes; 995 secret pages: PM ruling = slot-based reporting, exhaustive claim dropped; PR #252 = pipe_park_kill fix, head `1d7db6b87`, PR run 49118584616, in chain14 after #251; relay 998 = dongle preview-container guard `0bb48bd85..b54b5afb8` (Seat R); relay 997 = 2b.3 r5 `7fff7a828..9aca03f8b` (Seat Q); relay 996 = handle-kind check `742093481..55151d9c1` (Seat P; PR after the syscall-closure PR); relay 995 = secret pages r6 `9c0d41b71..42cc741c0` (decrement before the free); relay 994 = serial B0 note r4 `386935422` + build `e3b54eae4..8bc46b347` stacked on #250 (Seat J); returned: 991 PASS (I4b fully cleared at `ef22fc67b` + note `853dca82b`); 992 PASS (mem_quota fix cleared at `2fd480247`, Seat D opens PR); 990 retry visibility: two classifier gaps and one wording change to fix; relay 993 = ep_errors on the net summary `b1bd10bad..f56a8fe7b` (Seat K, stacked on #234); PR #251 = Arthur pinned READY, head `269c2ed22`, PR run 49116805748, in chain14 (follows chain13; items in scratchpad chain14.items); hashing: optimised `sha2` takes install_verify_only from 238 s to 14.2 s under emulation; relay 992 = mem_quota settle fix `872855fb3..2fd480247` (Seat D); write-guard decisions section r6 `0d061133f` read by the PM against relay 983: qualifications all present; the seven decisions sent to J.c. 13:45 UTC, awaiting his word, no guard change until then; relay 989: dongle fixes closed except the preview container not receiving CI; Seat R forwards it; relay 991 = I4b lock scenario `11f251ba0..ef22fc67b` + prior-art section `3bd340e50` (Seat M); relay 988 PASS: pipe_park_kill fix `cabd0527f` cleared, Seat N opens its PR; relay 990 = retry visibility step one `b989a75db..a805f4edc` (Seat P; touches ci.yml, so a full-alone PR); relay 989 = dongle section A fixes `9769906da..0bb48bd85` (Seat R); returned: 986 USB halt note READY for build; 985 boot-wait note one build condition; 987 secret pages one point (free boundary); 984 2b.3 r4 FAIL with four findings, sharing accepted, picks a/b/c given; relay 988 = pipe_park_kill scenario race fix `b989a75db..cabd0527f` (Seat N, test only); mem_quota retries traced by Seat D: designed order, scenario fix + B-26; relay 987 = secret pages r5 `e1279a79b..9c0d41b71` (five-class accounting, cutoff snapshot); relay 986 = USB halt note r3 `88790b8ba..f114bfc83` (Seat K); Arthur pinned READY cleared by PM read at `75522b80f` (relay 978 item 6 fixed), Seat K opens its PR; returned: 981 I4b PASS 1-8, lock scenario + prior-art section owed; 982 B0 note one wording point (sink tails); 983 write-guard r5 closed, section 11 needs five qualifications before J.c. reads it; relay 985 = boot-wait note r2 `f4ef9755b..469194a01` (Seat N); relay 983 = write-guard r5 `067338f89..ae5dd0143` incl. decisions section 11 for J.c. (Jarvis); relay 984 = 2b.3 r4 section 3.1 `7fff7a828`, installs on the inference stack (Janus); relay 979 returned MIXED on dongle section A: three fixes to Seat R (validate first, no if-present staging under CI, one verdict line); relay 982 = serial B0 note r3 `b44145c8b` (Seat J; gate inside the interrupts-off section); relay 981 = I4b Lens spring build `b03759af2..11f251ba0` (Seat M; lock-leg scenario is a follow-up); relay 980 returned OPEN on secret pages r4: producer accounting + quarantined completion state; PM ruling: limit the shutdown line to the cutoff snapshot; PR #250 = serial phase A, head `e3b54eae4` (code tree identical to the cleared `9111d6a43`), PR run 49111964482; LANDING chain13: after #115: #234 when green, #244, #249, #236, #238, #250, #208, #209, #210, #211, #217, #216, #212, #214, #220, #213, #231; 980 out: secret pages r4 `e1279a79b`, Seat R, Chad on Astra; 979 out: dongle section A build `9769906da`, Seat R, Jarvis; back: 975 USB halt note r2 three points Seat K; 977 boot-wait note FAIL Seat N; 978 pinned-size READY passes except a pre-existing zero-size floor in the decode, Seat K; LANDING 12:52 UTC: chain12: after #115: #234 when green, #244, #249, #236, #238, #208, #209, #210, #211, #217, #216, #212, #214, #220, #213, #231; PM RULING: the interface I1 work lands as ONE PR superseding #225, #226, #240 (built on #238; Seat M builds it after I4b; its two grants-view commits `6693be982`, `8b8f58c84` are unreviewed and get a first review); the revoke build then rebases onto main as its own PR; NOT A GAP: TCP sockets and listeners close through their own call (SYS_SOCKET_CLOSE) in every kernel; the K1 legs had used the generic close and ignored its error; fixed at `b1d1d89af` on `backup/k1-quiet-waits`; #235 one push will be `d5000293e..b1d1d89af` or later; 978 out: Arthur pinned-size READY `e81472f31`, Seat K, Atlas; back: 973 IRQ-window primitive FAIL (count saturation, GS in NMI print, skip-log deadlock) Seat L; 974 MAP_REGION r2 close, two test-doc points Seat L; 976 serial B0 r2 one bound open Seat J; HARNESS FINDING 12:40 UTC, note banked: every failed attempt is retried up to 4 times whatever failed; over 2026-12-06..13, 72 passes in 68 of 907 QEMU jobs (7.5%) came only after a failed attempt, 82% of those failures the scenario own FAIL; top: mem_quota 15, tick_preempt_ring3 10, pipe_park_kill 9, ot90_quiesce 4; PM ruling: visibility first (count and print every retry), triage the top scenarios, then the rule (a scenario FAIL is final); a timeout after BEGIN is not retried in the loop; 977 out: B-17 boot-thread wait design `f4ef9755b`, Seat N, Chad; out: 975 USB halt-recovery note r2 `88790b8ba` Jarvis; 976 serial B0 note r2 `706a7d052` Atlas; 974 out: MAP_REGION design r2 `f72f06318`, Seat L, Jarvis; banked Seat D note on feature gates inside syscall bodies; serial phase A CLEARED at `9111d6a43` (the 3B test fix `8b0985c82` plus a two-line clippy fix read by the PM); Seat J opens its PR now (the Lenovo has no serial port); 973 out: IRQ-window primitive build `331f51a3a`, Seat L, Janus (SMP core, cross-family); dongle design CLEARED at `2f9e28245`, section A building (host and QEMU, no real firmware in CI); secret pages needs NO new ledger row (`dd4c68dc8`); LANDING 12:20 UTC: chain11 replaces chain9/10: after #115: #234 the moment its PR run is green, #244, #249 (PR run 49107018455), #208, #209, #210, #211, #217, #216, #212, #214, #220, #213, then #231 (audio stack, PR run 49092137133); 971 back: #249 CLEAR BY SOURCE at `79404d038`, lands when its PR run on that head is green, ahead of #218; 972 back: secret pages r3 ownership closed, shutdown fallback and rendezvous open, Seat R; back: 966 write-guard r4: the copy hole CLOSED, three smaller points open, and the POINTER EXEMPTION IS A DECISION FOR J.c.; 967 dongle r4: section A ready to build, B two small repairs; 970 serial B0 note FAIL 2,3 Seat J; 972 out: secret pages r3 `3ec4eb0da`, Chad on Astra; 971 out: #249 three closes `79404d038`, Janus on Astra; relay 970 tip now `f3bbc41fb`; Monday checklist head `64dae4527`; ep_errors on the net-summary line at `f56a8fe7b` on `claude/net-summary-ep-errors`, unreviewed; 970 out: serial B0 note `60fa1948c`, Seat J, Atlas; #231 retargeted to main, head `4834bae87`, PR run 49092137133 queued; chain10 lands it after chain9; back 12:00 UTC: 962 serial phase A one test-coverage point Seat J; 963 print-sites note CLEARED `d6cfee614`; 964 syscall-closure check CLEARED `fec2052de`; 965 USB halt note revise Seat K; 968 revoke build CLEARED through `64ce2deca`; 969 ledger compression meaning PASS, room for a new row NOT shown; 969 out: ledger compression `78e4d9b78`, Seat R, Chad; secret pages r2 addendum `aac015341` (the unmap-to-zero window, a system cap, shutdown drain) goes with r3; 968 out: revoke F1 fix `64ce2deca`, Seat L, Atlas on Astra; B-22 row at `ebbb4a4da`; CORRECTION 11:48 UTC to the sized-READY ruling: the stat-only split would NOT have helped; the product Arthur reads his model from the boot-module path, which no mount serves, so the size lookup fails before stat-at is reached; new ruling: Arthur reports the pinned size for that path from one constant shared with the kernel pin, no kernel text; the stat split is not built; with the model preloaded the bound guards a step of milliseconds; 967 out: dongle note r4 `3a63706c9`, Jarvis on Astra; 966 out: write-guard THINK r4 `398fd9844`, Jarvis on Astra; 961 back: secret pages r2 FAIL on ownership transaction and a bypassing copy path, Seat R; 960 back: #249 the five original schedules closed, three stronger guarantees open, Seat N; out: 963 print-sites note r2 `d6cfee614` Atlas; 964 syscall-closure re-check `fec2052de` Chad; 965 USB halt-recovery design `0668622dd` Jarvis; the four weak-scenario fixes are CLEARED through `d57fdb704`; B-23 read-only answer: the Lenovo built-in keyboard and touchpad are PS/2 and unaffected; Monday AX88179 IS on the affected CDC-ECM path, a stall is a silent stop; checklist line approved; PM RULING 11:38 UTC: the audio stack lands as ONE PR: #231 retargeted to main carries #221-#224 (all five are full-alone, so five PRs would need ten full runs; one needs two); #221-#224 are closed as superseded when #231 lands; a revert takes all five; 962 out: serial phase A fixes `86aa7e520`, Seat J, Janus on Astra; out: 960 #249 round 3 `9fb048cec` Janus on Astra; 961 secret pages r2 `aa18e219f` Chad; PM ruling: the invariant ledger compression (I-14 to I-18) is approved as a docs-only consolidation rung, reviewed, before I-19 can be added; back: 958 dongle note r3 open on 1,3,4,5,9 Seat R; 959 rung 2b.3 note CLEARED `7ff5ce98d` as a conditional design; PM RULING 11:28 UTC on the sized READY: image A today is 1,612,101 B of kernel text against a 1,633,221 B ceiling; full dir-ops would be 9,328 B over; a stat-only split is about 4-5 KB and fits; Seat K builds the split and a product scenario, ceiling unchanged; cost of not having it is only on a hung Arthur load, 19 min against 4 min 40 s before the WM gives up; 959 out: rung 2b.3 note r3 `7ff5ce98d`, Janus on Astra; LANDING 11:27 UTC: chain9 replaces chain8: after #115, #234 the moment its PR run is green, then #244 (frame audit, green run 49078421550 on `640b10fbf`, code identical to the cleared `c3c63242a`), #208, #209, #210, #211, #217, #216, #212, #214, #220, #213; back: 956 MAP_REGION design FAIL Seat L; 957 scenario fixes PASS 1,2,4 and 5 closed, item 3 smallest-change fail Seat K; audio deferred log CLEARED `ea24e440d`, its PR stacks on #231 and waits for the queue; 958 out: dongle note r3 `ed0e587eb`, Jarvis on Astra; Seat Q audit `dacaf910f`: every NeoFS writer zeroes outside the hashed range EXCEPT the superblock copy blocks (512 bytes merged into the block; bytes 512-4095 never zeroed by the kernel); Seat Q measured about 1 ms interrupts-off for the two signature checks when optimised, about 70 ms in a plain dev build (`8eba7fecc`); 957 out: four weak-scenario fixes `deba2eac5`, Seat K, Chad; FINDING: the product image kernel lacks stat-at (no dir-ops), so the product Arthur always sends the unsized READY and the WM always uses its large-model bound; OT-133 sized READY has run only in one test leg; ties to the parked dir-ops-in-image-A text-ceiling question for J.c.; back 11:15 UTC: 947 write-guard r3 FAIL 3,4,8 Seat Q round 4; 952 long-IF=0 r3 CLEARED, primitive ready for build, Seat L; 953 secret pages FAIL 4,5 Seat R; 954 print-sites note FAIL Seat J, and it CONFIRMS HID and ECM have no stall recovery; 955 I4b note CLEARED `5b4e7aa08`, Seat M builds; 956 out: MAP_REGION windows design `b7c62e9ae`, Seat L, Jarvis; 955 out: I4b note items 2 and 4 `5b4e7aa08`, Janus; relay 947 tip updated to `ec99cd124`; 954 out: print-sites follow-up note `211118d43`, Seat J, Atlas; FINDING to place: USB HID and CDC-ECM only repost on an error completion and halt recovery is compiled for storage only, so a real STALL on a keyboard, mouse or network adapter may not recover; 953 out: secret-pages design `42cedfb56`, Seat R, Chad; back 11:00 UTC: 942 closure check one point Seat P; 943 switch-over CLEARED `225182494`; 944 serial phase A FAIL 2,3 Seat J; 945 rung 2b.2 CLEARED `022b447d9`; 946 dongle note r2 open Seat R; 948 audio log docs only Seat O; 949 print ring r3 open Seat J; 950 2b.3 note FAIL 2,5 Seat Q; 951 revoke F1 Seat L; out: 951 revoke R1 fix `beb71f0dd` Atlas on Astra; 952 long-IF=0 THINK r3 `6f7fa81e3` Janus on Astra; 950 out: rung 2b.3 note r2 `6e759cbf5`, Janus; out: 948 audio deferred log round 3 `50d5c3a90` Chad on Astra; 949 serial print ring THINK r3 `115b2ab78` Atlas on Astra; 947 out: write-guard THINK r3 `20f445e3e`, Jarvis on Astra; it adds a seventh decision for J.c.: the format rule "what is not hashed is zero"; out: 945 rung 2b.2 round 3 `022b447d9` Jarvis on Astra; 946 dongle note r2 `84ace0d65` Jarvis; PM ruling: take the secret-page mechanism (kernel zeroes pages flagged secret on unmap and teardown) as its own rung with its own design read, not a narrowed guarantee; 944 out: serial phase A note r2 plus build `d0f15146e`, Seat J, Janus on Astra; 943 out: switch-over fixes `225182494`, Chad; T0c branch now `685f858c4` (backlog renumber, comments and docs only); back: 939 #249 changes requested again, Seat N, next re-check on Astra; 940 I4a spring CLEARED `b03759af2`; 941 I4b note 2 and 4 open, Seat M; 942 out: syscall-closure check `33d0bdbfa`, Seat P, Chad; it found FIVE scenario groups on main whose programs call a syscall their kernel lacks, so the check they make is weaker than it claims: mount_authority, exit_codes_bounded, kill_ready_in_kernel, desktop_apps_reuse_boot, login_arthur_permission/contained/contained_mailbox; fixes assigned to Seat K on one branch, no PR yet; 941 out: I4b note r2 `71ea96762`, Janus; K1 last quiet-wait fix parked at `09cebde63` on `backup/k1-quiet-waits` until #235 run reports; 940 out: I4a spring one point `b03759af2`, Atlas; back: 935 long-IF=0 r2 FAIL 5,6,8 Seat L; 936 switch-over FAIL 2,3 Seat R; 937 dongle design FAIL in B, section A passes, Seat R; 939 out: #249 fixes `981d9717c`, Janus; LANDING 10:20 UTC: chain8 replaces chain6/7; after #207 lands it takes #234 the moment its PR run 49088297921 is green, since Monday's Lenovo image builds from main and needs #234 for the network-card line; order otherwise #115 #208 #209 #210 #211 #217 #216 #212 #214 #220 #213; 938 out: codec-identity round 3 `0b6a8b20e`, Atlas on Astra; relay 929 note tip now `b926c610b`; Monday checklist branch head `6c6208549`; 937 out: MT7601U-on-Lenovo design `4979c8e4b`, Seat R, Jarvis; J.c. asked 10:15 UTC whether a CI-built public image may carry the MediaTek firmware blob; back: 933 rung 2b.3 note FAIL 1,2,3,5 Seat Q; 934 revoke build one finding R1 Seat L; 936 out: Wi-Fi scan switch-over `cdef7385f`, Seat R, Chad; 935 out: long-IF=0 THINK r2 `173db0ab1`, Seat L, Janus; K0 cleared through `b7238e277`: the relay-922 worker-print follow-up is prints only, read by the PM; 934 out: revoke section 1c build `517f32eee`, Seat L, Atlas on Astra; 933 out: rung 2b.3 install-admission note `723c8358b`, Seat Q, Janus; its section 8 lists twelve items waiting on the write-guard decisions, including that a type-2 seed under today's guard would stop an installed system writing its own partition; back 10:10 UTC: 923 write-guard r2 FAIL 1,3,4,8 Seat Q; 924 2b.2 OPEN two Seat Q; 925 audio log OPEN 2,3,9,10 Seat O; 926 #215 CLEARED `39fc5709d`; 930 I4b note FAIL Seat M; 931 K1 one quiet wait Seat D; 932 spring one point Seat M; 932 out: I4a spring bounds `b024753f5`, Atlas; 931 out: K1 items 4 and 5 `d5000293e`, Jarvis; 922 back: socket-close prints clear `9e95ff35d`, K0 prints one fail, Seat D; 927 back: #249 changes requested, Seat N; 930 out: I4b Lens spring note `a69783c18`, Seat M, Janus; out: 928 Wi-Fi replay fixes `9be3561b1` Atlas; 929 HDA re-arm race note `387241073` Atlas; 927 out: #249 tick_preempt fix `4daa88138`, Seat N, Janus; 920 codec-identity FAIL 2-5 back with Seat O (next re-check on Astra); 921 serial phase A FAIL back with Seat J (next read on Astra); out: 923 write-guard THINK r2 `352aca03d` Jarvis; 924 rung 2b.2 fix `4e4cd98f3` Jarvis; 925 audio deferred log fix `6fe86578f` Chad; 926 #215 item 2 `39fc5709d` Chad; 922 out: K0 and socket-close leg prints, Chad; 916 K1 fix FAIL 4 and 5, Seat D; 917 K0 cleared `177659586`; 918 socket-close cleared `473385952`; 919 spring FAIL 2 and 3, Seat M; 921 out: serial phase A note `25a3b7145`, Seat J, Janus; 920 out: codec-identity rework `9c4189bca`, Seat O, Atlas; audio stack renumbered to CP-122 at #221 `2a9aa4e40` #222 `b9bd90e86` #223 `aab3718d3` #224 `c839302f4` #231 `4834bae87`, each needs a full run on its new head; 919 out: I4a spring stepper, Seat M, Atlas) (913 T0c-3c all closed; 914 Wi-Fi replay harness FAIL 2 and 6 back with Seat R; 915 #215 stage fix item 2 open back with Seat D). Out: 916 (K1 first-boot fix, Jarvis on Astra; `1b8bcdb12`), 917 (K0 syscall gap, Chad; `177659586`), 918 (socket-close narrow, Jarvis; `473385952`). **K1's hang, cause:** the scenario's worker called a syscall its test kernel does not compile, read the "no such syscall" answer as "not a dial capability", and waited silently; same class as #215's red. Source review cannot see a scenario kernel's feature closure. Seat P builds an xtask check that every syscall a scenario's user programs call is compiled in that scenario's kernel. Out: 915 (#215 stage fix, Chad; `69855503b`). #215's red was the PR's own test stage calling a syscall the product kernel does not have (not a product defect); fixed on the branch, new run queued. Out: 914 (Wi-Fi scan replay harness, host only, Atlas; `5fe3e5515`). Banked: 912 (serial print ring THINK r2 still open on eight items). **PM ruling, serial path:** split it. Phase A, small and first: the UART presence probe (stop writing an absent UART), separate timing of the UART half and the screen-mirror half of a print, and the audit's hot call sites moved to print after their lock drops. Phase B: the buffered ring, design continues at its own pace (next re-read on GPT-6-Astra). Lenovo Monday checklist is at `f28e48823` on `claude/lenovo-monday-checklist` (docs, lands after #234; sent to J.c.). Out: 913 (T0c-3c fix round, Atlas; `92d7a478b`). #218's red was the scenario `tick_preempt_ring3`, not the PR (Seat N: byte-identical kernels; the limit assumes three runnable on the boot CPU and four are); the failed shard is re-run, and Seat N fixes the scenario on its own branch ahead of other work. I3b-1 (the presence light follows the token rate) cleared at `51a97c0d1` (relays 890, 905 + PM check of the rate-meter fix against the reviewer's exact sequence); design at `7e8fb7722`. Its PR waits for I3b-0, #228 and the CI queue. Out: 912 (serial print ring THINK r2, Chad on Sol; `520986c4d`). Banked 09:20 UTC 12-13: 909 (rung 2b.2 FAIL: a trial release on a committed anchor can be replaced; Seat Q), 910 (long interrupts-off syscalls THINK FAIL, r2 with Seat L), 911 (audio deferred log FAIL, Seat O). Out: 911 (audio deferred log, Chad on Sol; `3dcfc3b15`). Out: 910 (long interrupts-off syscalls THINK, Janus on Sol; `5f0d61bf5`). Write-guard THINK is at `c668a2477` (survey plus the md-at-end rule); its r2 answering relay 900 is with Seat Q. Out: 909 (rung 2b.2 admission decision, host only, Jarvis; `5772b7f92`). #234 C1 and C2 cleared at `b1bd10bad` (relays 895, 899 + PM check of the ten-digit count cap); it lands when the run on that head is green. **K1 (#235) first boot FAILED:** its own scenario `net_socket_lineage` hangs on shard 3 in all four attempts, after the worker spawns and before any seam; Seat D is diagnosing (the off and one-CPU variants on the other shards will separate userland, kernel and SMP causes). Two source reviews had cleared K1; the boot is the proof, as stated. Seat L's revoke state model (`3d5f87b64`, section 1c) is read and accepted by the PM; build follows. Banked 09:00 UTC 12-13: 905 (I3b-1: one timing defect, Seat M), 907 (T0c-3c: three fails, Seat N), 908 (socket-close: three narrow items, Seat D). **CI results 08:45 UTC:** PR runs green for #211, #212, #213, #214, #216, #217, #219, #220, #221, #222, #223. RED: #215 (`product_integration` failed four attempts, neo-init exit 302; plausibly the PR's own, Seat D) and #218 (`tick_preempt_ring3` starved four attempts; Seat N to say whether it is the PR's). #221 now conflicts with main in `docs/concurrency-pitfalls.md` only (the PM added CP-117 to main). chain7 (after chain6): #211, #217, #216, #212, #214, #220, #213. Banked 08:45 UTC 12-13: 900 (write-guard THINK FAIL, r2 with Seat Q), 902 (serial print ring THINK FAIL, r2 with Seat J), 903 (codec-identity check: four fails, Seat O), 904 (socket-close: removal races closed; three items open, two answered by `340a19a0b`), 906 (Wi-Fi scan layer step 1 cleared at `6bc4d4ca3`). Out: 908 (socket-close narrow re-check, Jarvis). Relay 904 now points at `340a19a0b` (Seat D added the three design-read items). Out: 907 (T0c-3c, owner-facing side, never booted, Atlas; `e5cd44a0e`). Out: 906 (Wi-Fi scan layer, second fix round, Atlas; `6bc4d4ca3`). Seat Q starts rung 2b.2 (admission decision, host only) on `claude/ot129-pq-2b-1`; the write-guard THINK is at `8426e28e3` with a fetched survey. Out: 904 (socket-close build, fourth round, single-remover structure, Jarvis on Astra; `6b6d28b8a`), 905 (I3b-1 fix round, Chad; `1e36db079`). Banked 08:30 UTC 12-13: 898 (revoke: two mark-lifecycle sequences open, Seat L), 899 (#234: one test case, Seat K), 901 (#231 cleared at `00f57e2a6`). Out: 903 (deterministic codec-identity check, Atlas; `7908427fb`). Out: 901 (#231 control isolation, Janus; `00f57e2a6`), 902 (serial print ring THINK, Chad on Sol; `6e21204a4`). Speech S0 (#246) cleared at `7d107bffa` (relay 883 + PM check of the attribution NOTICE). The OptiPlex runbook notice is on main (`b35811ed2`). Out: 899 (#234 fix round, Chad; `6282bc65b`), 900 (write-guard THINK, Jarvis; `ab8c9db84`). Rung 2b.1a branch is at `9b3d598f7` with the guard byte-identical to main; there `trust_store_private` fails at its first write (the unchanged guard does not arm a type-2 volume), `trust_store_power_cut` passes. Banked: 897 (Wi-Fi scan layer: two points left, Seat R). Out: 898 (revoke round 3 fix, Atlas on Astra; `be4f91e51`). T0c parts 1, 3a and 3b cleared at `57d945783` on `claude/ot128-t0c-hardware-facts` (relays 872, 887, 882, 888 + PM check of the settle-timeout commit); the PR waits for #213 to land and for the CI queue. The prints-under-locks audit is on main (`8373eefe8`): every kernel print writes the UART with interrupts off for the whole line; Seat J writes the design for a buffered serial path. I3b-0 cleared at `c558e971e` (relays 871, 889 + PM check of the probe requirement); its PR body draft with the Weakened section is `Plans/DRAFT-PR-2026-12-13-ot127-i3b0.md` on `claude/ot127-i3b-pr-body` at `0ad0df5dc`. Banked: 896 (socket-close build still open after three rounds; the remaining defect is structural: more than one remover of a connection, so a pending TIME-WAIT retirement can be pre-empted; Seat D). Out: 897 (Wi-Fi scan layer fix round, Atlas; `36492cd80`). Note: seats report the close-gate script flags STALE BASE when main gains docs-only commits while it runs; by the docs-only tree-identity rule they may run its host steps directly and say so. **Rung 2b.1a landing state:** cleared content is the tree at `be469b625` (the type version with no guard change), but the two trust-store scenarios do not pass there, because the unchanged guard will not arm a type-2 volume for writes. So rung 2b.1a cannot land until the write-guard design is settled and J.c. agrees a guard change. The guard part is isolated as `32f2e6e92` then `71533269d` (rewritten so the feature-off kernel compiles the same code; relay 892 read the earlier form). Seat Q measured the kill-switch cost of the newer-release diagnosis: +256 bytes of code with default features, +320 code and +192 read-only data with the boot path that prints it. Out: 896 (socket-close build, third round, Jarvis on Astra; `c46230024`). Banked: 895 (#234 C1 and C2: four fails, Seat K). CP-117 is on main (`d5ed40c68`). Banked: 894 (H2 behind Home cleared at `ac6de254d`). CI queue at 07:45 UTC: 27 queued, eight running. Out: 895 (#234 C1 and C2, Chad; `16430d163`). Banked 07:50 UTC 12-13: 887 (T0c part 1: one item open, Seat N), 889 (I3b-0 notes: two points, Seat M), 890 (I3b-1: six fails, Seat M), 891 (2b.1a r2 and the type version cleared at `5a40aa46f`, except the guard lines), 892 (write-guard type-2 change FAILS), 893 (revoke round 3: one finding open, Seat L). Out: 894 (H2 behind Home, Chad; `ac6de254d`). Rung 2b.1 (floor reset + root-authoritative epoch) cleared at `b0c748794` on `claude/ot129-pq-2b-1` (relays 847, 866, 884 + PM check that the last commit is the one test and the report); the plan's fourth stated limit is at `d87605d05`. #234 has C1 (the eth0 on-screen summary, `e7885f4b1`); its review waits for C2. Out: 893 (revoke round 3, Atlas on Astra; `03a56e64d`). Seat R's AR9565 design skeleton is at `40e4f46a3` on `claude/ot131-ar9565-design` (the 802.11 side, no build; its review waits for the first Lenovo photo). Banked 07:35 UTC 12-13: 885 (socket-close build still open, third round, Seat D), 886 (Wi-Fi scan layer: four fails, Seat R), 888 (T0c 3a+3b cleared at `cfbb2416a`, subject to 887). Out: 891 (2b.1a r2 re-check, Janus; `5a40aa46f`), 892 (the write guard's two-line change, Jarvis; `fd9e175b5`). **For J.c.:** Seat Q's type-version commit changes the block write guard (with the trust-store feature it also recognises a type-2 NeoFS superblock). It does not land without his word, whatever relay 892 says. Out: 889 (I3b-0 notes and capture, Atlas; `025644103`), 890 (I3b-1 token rate, Chad on Sol; `41c80dc47`). Out: 887 (T0c part 1 fix round, Janus on Sol), 888 (T0c 3a+3b fix round, Atlas); both on `claude/ot128-t0c-hardware-facts` at `cfbb2416a`. Out: 886 (Wi-Fi scan layer step 1, host only, Atlas; `d2654002c`). New PRs: #247 and #248 (lend-hang fix, stacked; opened before the hold reached Seat L). Banked: 884 (policy-epoch rule cleared at `02923754c`; one test to add, Seat Q). Out: 885 (socket-close build fix round, Jarvis on Sol; `6bf7def6d`). Lenovo network THINK cleared at `85746bb0f` (relay 877 + PM check: the fallback ladder and the on-screen diagnosis gap are stated; Monday may end with photos and no lease). **PM ruling:** Seat K builds C1 (an eth0 evidence summary on screen) and C2 (a flag that holds the evidence on screen in the Lenovo image) as two commits on #234, each with a narrow review, so one landing carries them. **CI queue (07:10 UTC 12-13):** 39 runs queued, four running at a time, about two hours each under contention; 14 full PR runs sit ahead of #207's landing run (fired 06:07, not started). Kernel PRs are full-alone, so they cannot share a landing run. PM hold: no new PRs are opened until the queue drains (cleared and waiting: lend-hang at `f4d9fce4b` / `bf3740eff`, K0 at `b7a1f589b`, I3b-0 at `c899f2b7b`, runner status at `2171fe217`). The PM tried to defer the queued runs of PRs that cannot land for many hours (ids kept in the scratchpad file `deferred-runs.txt`); the call was refused by the permission check, so it waits on J.c. Banked 07:10 UTC 12-13: 880 (#231: one item open, control isolation, Seat O), 881 (lend-hang fix cleared; Seat L opens the PRs), 882 (T0c 3a+3b: three fails, Seat N), 883 (speech S0 #246: attribution, Seat O). Out: 884 (policy-epoch rule, Jarvis; `02923754c`). Out: 883 (speech S0, PR #246, Chad; `a4f5ea0ef`). New PRs: #245 (OT-132, stacked on #209, cleared), #246 (speech S0, host tooling). Seat R builds the chip-independent Wi-Fi scan module, step 1, host only. Banked 07:00 UTC 12-13: 877 (Lenovo network THINK: fallback and failure diagnosis missing, Seat K), 878 (2b.1a r2: fixture not committed, two doc corrections, Seat Q), 879 (K0 build cleared at `b7a1f589b`; PR after #233 and #214 land). #234 (Lenovo run image) cleared at `d933b9242` and is first in chain7 once chain6 ends and its PR run 49078604251 is green. Frame-audit fix is PR #244 (Seat Q). Out: 882 (T0c 3a+3b, session-start side and two-boot scenario, never booted, Atlas; `78d65f1ac`). Speech THINK cleared at `74c0a2049` (relays 833, 868 + PM check: the maintainer of the vendored out-of-vocabulary model is named, the two notes taken). Speech S0 (hand-labelled fixtures, host only) may start after Seat O's two audio follow-ups. Out: 881 (lend-hang slow retry, Janus; `bf3740eff`). Out: 880 (#231 capture cell, strict again, plus the lap-clock and indicator-thread fixes, Janus on Sol; `09305306f`). Out: 879 (K0 identity fix, Chad; `b7a1f589b`). Socket-close THINK cleared at `6da2192b6` (relays 840, 861, 869 + PM check of the TIME-WAIT pressure analysis: a peer can fill the table under stated conditions; recorded rule: the first remotely reachable listener gets a per-listener quarter of it). The socket-close BUILD is not cleared (relay 874 FAIL); its range is now `1240b32ca..46c3c5734`. Out: 878 (rung 2b.1a r2, Janus on Sol; `99e03977f`). **PM rulings for Seat Q (2026-12-13):** build the superblock type version 2 ("may hold a kernel-owned record"; a higher version with a valid checksum reads as "installed by a newer release"), under J.c.'s accepted one-way format change; build the root-authoritative policy epoch on rung 2b.1 now as its own commit. Banked 06:50 UTC 12-13: 874 (socket-close build FAIL, blocking double orphan reservation, Seat D), 875 (#236 cleared at `ee94aa5af`), 876 (OT-132 cleared at `e5776247a`). Out: 877 (Lenovo network THINK, Atlas; `892e1c1c0`). Banked 06:45 UTC 12-13: 872 (T0c build part 1: four fails, Seat N), 873 (#234 PCI line: add a cap, Seat K). Frame-audit fix cleared at `c3c63242a` (relays 853, 867 + PM check of `c880763ab..c3c63242a`: the replacement sequence is a scenario leg with a control, and the panic names the bound); Seat Q runs the close-gate and opens the PR. Out: 876 (OT-132 round 5 re-check, Janus on Astra; `e5776247a`). Out: 875 (#236 rebase conflict re-check, Janus; `ee94aa5af`). **Seat J opened eight PRs 2026-12-13, landing order:** #236 stale front (main), #237 pointer order (main), #238 park rule (main), #239 H6 (on #238), #240 Super+G (on #238), #241 H3/H4 ticks (on #238), #242 sak-lock guard (main), #243 ordered checks (on #237). #236 needs relay 875 before it lands; the others were replayed without conflict. Out: 874 (socket-close build, Jarvis on Sol; `8412d15e8`). #211 and #212 PR runs green. Out: 873 (#234 new commit `4e364f633`: a PCI line for every driverless network device, Chad). Banked 06:35 UTC 12-13: 869 (socket-close THINK: one analysis to add, Seat D), 870 (K0 build: nine pass, identity not enforced by the API, Seat D), 871 (I3b-0 cleared at `c899f2b7b`). Out: 872 (T0c build part 1, SMP core, Janus on Sol; `9887d4e57`). Runner status cleared at `2171fe217` (relay 863 + the timeout fix, PM-checked: the diff validates the timeout and refuses origin calls with no `timeout` program); its PR follows #210. J.c. sent the Lenovo base label: the Wi-Fi card is a Qualcomm Atheros QCNFA335; Seat K has it (the serial number in the photo is not recorded anywhere). Out: 871 (interface I3b-0 build, Atlas; `c899f2b7b`). Banked 06:20 UTC 12-13: 867 (frame audit: a unit test and a message to fix, Seat Q), 868 (speech THINK: cleared once the maintainer is named; PM ruling: the OT-126 speech lane maintains the vendored out-of-vocabulary model). **J.c. 2026-12-13:** wants the Lenovo on Wi-Fi; power brick arrives Monday; see Seat K network THINK (`docs/THINK-2026-12-13-lenovo-80e3-network.md`, in progress). K1 is PR #235 (opened by the PM; Seat D's create call was refused). Out: 869 (socket-close THINK, TIME-WAIT 60 s and its cap, Janus; `56bbf2f50`), 870 (K0 holder-rule build, Chad; `2ce6b16f1`). **Landed:** #206 as `04781f9f5`; #207 landing run live. Banked 06:05 UTC 12-13: 863 (runner status, one point open, Seat P), 864 (#234 cleared at `02664b69b`), 865 (OT-132 round 5: one docs mismatch, Seat R), 866 (floor reset cleared at `033a24000`). Out: 868 (speech THINK r2, Chad; `2003e5323`). Held: the #231 re-check (`4bd7a25f0..a9c6be0b4`) until Seat O answers the tighten-the-cell instruction. Out: 866 (floor-reset test fix, Jarvis; `033a24000`), 867 (frame-audit fix, Janus; `5c7d5bc3f`). Out: 865 (OT-132 round 5, Janus on Astra; `e4278fea8`). Banked 06:00 UTC 12-13: 859 (T0c THINK cleared at `edcce124f`), 860 (K1 build cleared at `ce924e215`, source review; Seat D opens the PR), 861 (socket-close THINK: cleared once TIME-WAIT is 60 s and stated as a deviation), 862 (R3B cleared at `bc41fea72`). Out: 864 (Lenovo run image re-check, Chad; `02664b69b`). I3b THINK cleared at `832786935` (relay 858 + the one-row fix, PM-checked); Seat M is building I3b-0. Out: 863 (runner status re-check, Atlas; `b79caa4be`). Out: 862 (R3B overrun ordering, Janus; `bc41fea72`). **Landing:** chain7 (waits for chain6, then #215, #233, #211, #217, #216, #212, #214, #218, #220, #213, one at a time, each after its own PR run is green). Banked 05:50 UTC 12-13: 855 (Lenovo image, three fails, Seat K), 856 (capture cell, three fails, Seat O), 857 (#233 cleared at `72684e60b`; holder rule r4 cleared at `5d7e8121b`), 858 (I3b THINK cleared once the Apple prior-art row is fixed, Seat M). Out: 860 (K1 build fix round + THINK r5, Jarvis on Astra; `ce924e215`), 861 (socket-close THINK r3, Janus; `7f59858ae`), 859 (T0c THINK r5 narrow re-check, Janus; `edcce124f`). Banked 2026-12-13: 847 (floor reset passes; one test fix, Seat Q), 851 (model-delivery THINK cleared at `c6167ef77`), 852 (T0c open in part, Seat N), 853 (frame audit, three fails, Seat Q), 854 (runner status, four fails, Seat P). **PM ruling (relay 847 item 9):** the policy epoch becomes root-authoritative (a manifest's epoch must equal its authenticated root's epoch); no recovery path is designed because nothing is installed anywhere yet. Outstanding: 858 (interface I3b THINK r2, Chad; `2a5ae80dd`), 857 (the exact lookup's new commit, PR #233, and the holder-rule THINK r4, Atlas), 856 (the capture-cell change, PR #231, Janus; `86d92ddd9`), 855 (the Lenovo run-image workflow, PR #234, Chad), 854 (the runner's status markers, Atlas; `07b30f5eb..1ad79541d`), 853 (the frame-audit fix, Janus; `dd47c3af8..70376f107`), 852 (T0c THINK r4, Janus on GPT-6-Astra; `70c7d0b08`), 851 (model-delivery THINK r2, Jarvis; `c6167ef77`), 847 (the anti-rollback floor reset build, Jarvis; `bd59f17f6..5eb2d5a25`), With the seat: 842 (K1 build: six failed items, not boot clearance; D), 843 (OT-132 round 4: two points on containment reporting and the EHCI release; R), 845 (audio R3B: a pending -EPIPE must come before new samples; O), 840 (socket-close THINK: five design fails; D), 833 (speech THINK: the survey dates, the text-to-speech licence picture, the cost count and the oracle contract; O), 827 (rung 2b.1a THINK: four design points before any freeze; Q), 825 (lend-hang fix: one stale pitfall line, then the narrow re-check of the slow retry; L), 824 (rung 2b.1: one documentation obligation; the floor reset waits on J.c.; Q), 820 (lend-hang fix: after the 30 s expiry a late grant receive can wait for good; L), #200-#205 (the OT-127 stack no longer merges onto main after #158 and #166 landed: rebase, new PR runs; M), 818 + 816 (EHCI handoff: one comment and the PR body; PCI PR #208: source dates in the trap bank; K), 787 (by-kind transfer rule THINK: the kernel has no trusted module identity at install, since every module but worker and init is named `user-process`; the install path is exercised for one kind only; D), 776 (K1 design: the broker's wildcard capability can listen; in-flight I/O and the peer after a revoke; the scenario; D), 760 + 761 (OT-132 round 2: F6 EHCI under VT-d, a scope cut proposed; F9, F10; four wording items; R), 754 + 755 (revoke round 2: the fsync result after the rename is discarded; stale pending marks with handle reuse can skip the record rewrite; L), 737 (interrupts-off measurement design FAIL twice; parked by the PM in favour of the witness runs plus the syscall survey; L), 724 + 725 superseded by relays 760 and 761 (OT-132 fix round 2; R). PR #115 is review-cleared at `a4f506ad9` on `claude/ot101-entries-lock-rebased` (relay 756, round 5); Seat Q updates the PR head and fires the full head run; it is SMP-core, so it lands alone. PR #206 (Seat J's park-latch fix for the #197 defect) is review-cleared at `50de5b0f2` (relay 731), rebased docs-only to `b1c1ed628` with identical code subtrees; it lands when its own full-tier PR run 47746974418 is green. PR #207 (Seat N's flaky slab-magazine test fix, `656e4d25e`) is review-cleared (relay 734) and lands when its run is green (tools only). Cleared and waiting for landing mode: Seat P's overdue-relay check `07b30f5eb` (relays 836 + 848) and the landing check's stale-folder refusal `da0afcc26` (relays 836 + 848; the last commit is one test, checked by the PM to touch tests only); two PRs, since the landing-check script cannot be stacked on; PR #215, the image A networking fix, at `8d44578c2` (relays 821, 822, 834, 850); the K2 design at `b270c4067` (relay 839; build after K1); MSI clears MSI-X `be18a80bc` (relays 828 + 841; its PR opens after #209 lands); the K1 design at `53caa8d93` (relay 835; its build is in review as 842); the ACPI port-range rule, PR #217 head `d4d14e8d2` (relay 829; the one documentation item was added in a docs-only commit the PM checked); rung 2b.0 with its guard `670e2deec` on `claude/ot129-pq-2b-0` (relays 775, 809, 826); the runner's automatic cleanup `3993811d3` on `backup/relay-runner-cleanup` with the relay-queue lint `7d188e4d1` (relays 817 + 819; two stated limits; Seat P opens its PR now, since J.c. asked for it; the runner on the box must be restarted after it lands); by-kind refusals as one list `d8602104e` on `backup/by-kind-refusals` (relays 796 + 815); H6 lock key without a pointer `1cdaf1b13` on `claude/wm-park-sak` (relays 791 + 813; after the park rule); rung 2b.1 trust record code `faf67bdd7` (relay 809 items 5-7; the design re-check 806 is still out); Seat P's landing board `8cabab3b1` and unbanked-returns script `808e696b2` (relay 807); T0b machine report `5808335e4` on `claude/ot128-t0-tier-picker` (relays 778, 792, 808; the last commit is comments and docs only, checked by the PM against `bc17c68c7`); stale-front fix `955aef71b` on `claude/wm-yield-front` (relays 779 + 797; a fix for a defect on main, its PR opens after #206 lands); audio R3 capture `50d045696` (relays 781 + 782 closed; its console cell's mid-batch strip read stays in the gate list); Seat P's close-gate feature clippy `1c2444e9c` and relay-queue lint `3a0cc08e9` (relay 786 PASS); audio R4A parser `f01201398` (relay 785 PASS); T0a the tier-picker rule `3c8953bcd` with its zero-hash KAT at `82a7fa6f8` (relay 777; the KAT sits on top of T0b's commits, so it lands with or after T0b's fix round), Seat M's Super+G on the park rule `782e4debe` (relay 774; after the park rule), the C0 measurement probe `4384c334f` (relay 769), Seat J's shared park rule `f47fd4a52` (relays 739, 765; opens right after #206), the G1 GPU config-space probe `97d74194e` (relay 771; `971a60f47` plus the docs-only wording fix), Seat J's H3 and H4 park ticks `ddfa1975d` (relay 770; after the park rule), the audio R2A play-race fix `0c9bef8b9` on top of R2A `a92acdc3c` (relay 767), the CCP TRNG `cc52b6a24` (relays 748, 768; after the shared PCI fix), the sak-lock build guard `02c15b0f3` (relay 766), OT-129 rung 2a with the root-version field `832d71da6` / `c5edbbf3b` (relays 750, 751), the ordered-checks fixes `d57633305` (stacked on `78fc473ac`; follow-up: a shared yield/hold token), the pointer-order test fix `78fc473ac` (open first; it removes a landing-run flake), the x87 pointer scrub `b82a2bb65`, FB present `ab8004061`, the product feature guard `dd7f4958`, sparse KV `37c75c4d9`, the EHCI timeout halt `b7747aac5`, audio R3B `4c92c95ad` (after R3). Seats also report on their PRs: sweep PR comments every hour.
689 + 690 (x87 scrub, Seat K), 692 (FB present, Seat L).

**Landing queue 02:20 UTC 12-07:** #197 LANDED as `0ebaa11aa`. One sequential chain (`scratchpad/chain-all.sh`): #158
(run 47731992715, the landing-mode unlock), then #166, #200 alone, #201-#204 as one batch, #205 alone, #193.
*PM error 12-07:* three chained watchers each waited on the previous one's output file for the word ALL-LANDED;
#197's landing printed it, so the #166 and #158 watchers both fired at once and both recorded the same run id.
Nothing landed wrongly (caught while both runs were queued); #166's run was cancelled and it re-fires after #158.
Rule: one landing script, run in order, that confirms each new run id differs from the last; never chain watchers
on each other's text output.

**Audit 2026-12-07 00:30 UTC (J.c. asked for a full one). Checked: every relay line, every open PR's last comment and
checks, every claude/* branch against main, the ten seats, the scheduled tasks, 24 h of CI runs, this file.**
- Landed since the snapshot: #173 (`73331d651`, docs). #197's fix `e7dc39ec7` is green (run 47714887162); it lands
  when relay 686 passes. #158 has a new head `d664cb976` (Seat P's item-3 fix; PR run going).
- #193's Test-weakening guard is red (2 unexplained): Seat P adds a `Weakened:` heading with its relay-684 fix.
- #115: read `claude/ot101-entries-lock-rebased` @ `bc20a33d8`, not the PR's stale head (its old run is red). The
  full-alone run goes after relay 688 clears. Seat Q is adding the missing throttle-across-a-flip scenario.
- Seat Q opened #198/#199 on the PM's wrong message and closed them on the correction; nothing ran to completion.
- Pushing to `claude/ot61-**` starts the 8-job closure build: Seat D holds work on `backup/ot61-*` names instead.
- Old-branch triage done (Seat D, `Plans/AUDIT-2026-12-07-old-branches.md`): 55 `claude/*` branches older than 11-29
  with commits not on main and no PR. 34 landed otherwise, 13 superseded, 6 scratch, **2 live**: (1)
  `claude/a2-lock-hold-belt` commit `781341a63`, a 6-line `compile_error!` that refuses `lock-switch-test` with
  `product-integration` (Muse's note on #111); main has the feature and no guard. Seat D re-applies it as a small PR
  when landing mode lifts. (2) `claude/ot58-docs-followup`: the rule that a PR adding a file under `kernel/`
  classifies it in the same PR (CORE_PATHS / NON_CORE_PATHS), and the relay-283 THINK paragraph; docs only, to be
  re-applied by hand.
- The repo has 763 branches. For J.c. to delete when convenient (seats and the PM get 403): the five ot61 ones
  already listed, `claude/seatd-n1-fetch-backup`, `claude/seatd-s3b-r2-backup`, `claude/seatd-s4a-r2-backup`, the
  audio `-onmain` and `-d99720b` copies once Seat O confirms, and whatever the triage marks SCRATCH.
- No scheduled full CI exists on this repo (only the daily preview image). Full tier runs at every landing, so main
  is exercised at each landing but not between them.
- Seat K's cleared EHCI lane, rebased onto main `9e6182627` (12-07): timeout halt `b7747aac5` (cleared, relay 696), E11 build
  `82a5ce23e`, E11 `d69c476b3`, DMAR converge `0e9223e1d` (all `=`; Seat R's OT-132 stacks on the last).
- Seat J's cleared branches, rebased onto main `cb34491a3` (12-07), all `=` or context-only, reviews carry:
  session language `54a0aa663`, editor catalog `a42e2cbfd`, E3 editor clipboard `6bff602b8` (on the catalog; lands
  after it), C1 clipboard host `e576700c0`, files-core handle model `0b9e0c0e8`.
- Relay annotations before 414 were never written (old convention); only 414 onward are meaningful to grep.

**Lessons from 12-06 (standing):**
- *Every relay names a RETURN file that doesn't exist on main.* Relay 659 reused relay 564's file name, so
  `unbanked.sh` (which only checks the name is on main) never flagged it and #158 sat 15 h on an unread FAIL.
  `unbanked.sh` now also flags a RETURN whose content differs from main's.
- *Before calling a relay unrun, look for its return under an older name or branch:* both 637 and 659 had returned
  into earlier relays' files. Only re-queue (new id; the runner runs each id once) when nothing turns up.
- *Track the queue from the board, not memory:* `scratchpad/board.sh` lists every open PR against its last
  review-log line; branches with cleared reviews and no PR are listed by the branch audit (cleared, part C).
- *Hold docs pushes to main while a stacked run is pending*; a push voids the stack.
- *Publish-scan false positive:* USB/spec section numbers (four-part § references) read as IPv4. Check each hit, then land by
  hand: ancestor check, push, comment (GitHub marks the PR merged).
- *Full-alone PRs need a green full run on their own head before the batch.*
- *A stall red, not a lost key (Seat L, 12-07):* `login_arthur_permission` failing on `hid-keyboard: report slots
  exhausted` is the host/guest stall only if all three hold in the failing boot's serial: that failure reason; a
  `report slots exhausted count=N gap_ticks=G gap_mcycles=M` line with G small and M in the thousands; and the end
  lines `hid-keyboard: key presses=K`, `input: keys evicted=0`, `XTASK hmp keys_sent=K` with both K equal. Then re-run
  the failed job once and record it. Sent != decoded or evicted > 0 is a real loss. The check is not weakened while
  the stall is being diagnosed (Seat L, `diag/tick-stall`).
- *Close-gate gap (Seat L, 12-07):* `scripts/worker-close-gate.sh` runs kernel clippy on default features only, so a
  change confined to feature-gated code (atrium, the g1 compositor) can pass it and not compile. Seats build a
  scenario kernel (`cargo xtask neo-test --build-only <scenario>`) before reporting a kernel change. Seat P is adding
  CI's feature-clippy list to the close-gate.
- *A second load flake on main (Seat L, 12-07):* `desktop_pointer_boot` orders the WM's `DESKTOP pointer forward ...
  local=X,Y` before Arthur's `DESKTOP arthur pointer ... local=X,Y`, but the two lines come from different processes
  and can print in either order under host load. Every pointer event present with only that order wrong is the
  flake: re-run the job once. Seat L is fixing the check (`claude/desktop-pointer-order-check`).
- *More ordering races in scenario checks (Seat D's audit, `Plans/AUDIT-2026-12-07-cross-process-ordered-checks.md`):*
  of 23 checks that order lines from two processes, 7 are races in 6 sequences, 14 are safe, 2 are held only by
  timers. The worst is the shared yield-to-hold block (xtask 25463), used by desktop_idle_parks, desktop_idle_spins,
  desktop_home_boot, desktop_icons_boot, desktop_pointer_boot and desktop_resize_boot, and the Lens block has the
  same shape. Two (desktop_apps_arthur_yield_hang_boot, desktop_windows_arthur_hang_boot) type a key on an early
  line and can lose it. Seat D is fixing them on Seat L's pattern (one sequence per process, tied by content).
- *Correction, the stall's side is NOT settled (Seat L, 12-07 03:18):* the "vCPU ran for the whole gap" figure came
  from schedstat run time, which also counts the vCPU thread's time in the host kernel. A host-side stall (for example
  direct memory compaction for a huge page while heavy compiler jobs fragment host memory) would look the same. Treat
  run 6 as "the guest made no progress for seconds with IRQ0 raised", not as proof of a guest interrupts-off section.
  The discriminator is the vCPU thread's user time against system time across each gap, with the host's compaction
  counters sampled alongside; Seat L is adding both. Both stalls so far came while Seat L ran heavy compiler jobs in
  another tree; the failing-build loop alone (run 12) did not reproduce it. The item below is superseded on this point.
  The exact syscall-window measurement is parked after two failed design reads (relays 726, 737); the survey of long
  interrupts-off syscalls stands on its own and leads to a fix THINK either way.
- *The stall is the guest's (Seat L, 12-07 02:30):* a traced run under build load caught it. QEMU kept raising IRQ0
  at the normal rate and the vCPU thread ran for the whole gap (5.54 s of a 5.55 s gap) without taking it: the
  kernel ran for seconds with interrupts off. Not the host; the "report slots exhausted" check stays. Working
  hypothesis: syscall paths that run with IF=0 (SYSCALL masks IF; only some bodies opt into IF-on) and scale with
  load under TCG. Seat L is naming the path (a direct longest-IF=0 measurement, design note first), then listing
  every long-running syscall and whether it runs IF-on. The fix is SMP-core: a THINK and a cross-family review
  before code. This likely explains the week's timing reds (tick_preempt_ring3, the lost keys, #197's timeout).
- *Refusal codes claimed:* 12 REFUSED_BUSY and 13 REFUSED_OUT_OF_TURN are Seat L's (10 and 11 are taken on main).
- *A defect on main from #197 (Seat J's own audit, 12-07):* `e7dc39ec7` put the click-latch checks inside the shared
  `Scene::park`, and nothing clears the latches when the session loop exits. A chip or window click latched in the
  same pass as Arthur's Yield to Home makes Home's park spin at 100% CPU and fires the stale click on resume
  (`next_client` had the same shape before #197). Narrow, not red. Seat J is fixing it first on
  `claude/wm-park-latch-scope` (checks move to the session loop's deadline; latches cleared on exit; a test that
  fails on `0ebaa11aa`). It opens and lands as a fix under landing mode, after a cross-family re-check. H2 to H6
  (missed service while Home shows, an unwatched Lens exit, and others) go in `claude/wm-park-pending-work`.
- *Docs can redden CI (PM error, 12-07):* `scripts/check-monolithic-identity.sh` runs in the Build Checks job over
  `docs/` and `Plans/`, and fails on a line that has the word for the other kernel design next to one of our own
  names. A banked reviewer RETURN (relay 698, quoting the GuC's status names) tripped it, and #158's landing run
  went red on it. Run that script, with the publish scan, before every docs push; reword a reviewer's line if it
  trips (two lines of that RETURN were reworded, meaning unchanged).
- *Seat messages that never fire (12-07):* two of Seat Q's messages to the PM were created as triggers with no time
  set, so they sat enabled and undelivered for 30 minutes. Every hour, list enabled triggers
  (`list_triggers enabled:true`) and read any that target the PM session and have no `next_run_at`; their text is
  in the listing.
- *An hourly check runs in the PM session (J.c., 2026-12-06):* board, idle seats, landing-mode lift condition.


This is the PM's live notebook (J.c., 2026-12-04). It answers: who is working on what right now, what is waiting on
whom, and what number comes next. **Any PM session, new or continuing, reads this first and updates it whenever
something changes:** a seat starts or stops, a relay is queued or returns, a PR lands, J.c. decides something.

**Relays run themselves (J.c., 2026-12-05).** The Codex and DeepSeek reviewers run on the Linux box and take relays
straight from `Plans/RELAY-QUEUE.md`. The PM queues a relay there and that is all: never ask J.c. to paste one, and
never tell him reviews are waiting on him. Watch every PR's comments for seat reports, not only the seat messages.

**Sweep every open PR's last comment at the start of each session and after any restart (2026-12-06).** Seat P's #158
and #182 reports, Seat N's #136/#183 note and Seat P's #166 report sat unanswered for 15 hours because they arrived as
PR comments before a comment watcher existed; four reviews were never queued. One command lists them:
`for n in $(gh api "repos/SecondStageTurbine/LogansOS/pulls?state=open&per_page=100" --jq '.[].number'); do gh api "repos/SecondStageTurbine/LogansOS/issues/$n/comments?per_page=100" --jq 'if length>0 then .[-1].created_at+" "+(.[-1].body[0:160]) else empty end'; done`.

**Decided 2026-12-07 by J.c.:** ship Intel's GuC firmware for the Zenbook's GPU (`xe/ptl_guc_70.bin`, GuC only; rule in
`CLAUDE.md`). No scheduled nightly full run: every landing already runs the full suite on what lands. `xe`'s MIT
files fall under the existing vendoring rule, so that needed no decision.

**Pitfall-bank (CP) numbers are claimed here before use (2026-12-07).** Unlanded branches were picking the same next
**Syscall numbers are claimed here too (2026-12-13).** Claimed, not on main yet: 0x56 SYS_MACHINE_REPORT (Seat N, T0 branches); 0x60 SYS_MAP_SECRET, 0x61 SYS_WIFI_JOIN, 0x62 SYS_WIFI_STATUS, 0x63-0x6F reserved for that block (Seat R). Test probes: 0xF0C lineage seam (Seat D, K1); 0xF0D net-dial seam (Seat D, K0); 0xF0E secret-frame number, 0xF0F frame-is-zero (Seat R); 0xF10 tick-phase marker (Seat N, #249). Next free test probe: 0xF11. Ask the PM before using a number.

**Backlog row numbers are claimed here too (2026-12-13).** `docs/BACKLOG.md` on main ends at B-16. Claimed: B-17 #249 (Seat N, boot thread yield-spin); B-18, B-19, B-20 the T0c branch (Seat N; it wrote them as 17-19); B-21 the revoke build (Seat L; it wrote B-17); B-22 the ELF loader accepting a segment inside the heap window (Seat L); B-23 USB HID and CDC-ECM have no endpoint-halt recovery (Seat K, design note first); B-24 a stat-only split for an Arthur that reads his model from the installed volume (Seat K, row rides with the pinned-size PR); B-25 send on a dead TCP handle answers no-such-syscall on kernels without the dial-capability arm where it should answer bad-handle (Seat D, after K1 lands). B-26 `sys_wait` returns before the child's memory is uncharged, so a parent that allocates at once can be refused for a short window (Seat D; found from the mem_quota retries; a THINK first). B-27 a reset for a loopback connection reaches the peer only at the next dial, send or the once-a-second net tick (Seat D; found when K1's lineage scenarios first ran past T9). Next free: B-28. Ask the PM before using a number.

number. **Updated 2026-12-13:** main's highest is CP-117, which the PM gave to Seat J's park entry on main without reading this list (it had been claimed by Seat K); that is the PM's error, and it cost the audio stack a second renumbering. Claimed now: CP-114 Seat Q (#115); CP-118, 119, 120 Seat R (OT-132, PR #245); CP-121 Seat K (x87 pointer scrub, moved from 117); CP-122, 123, 124 Seat O (the audio stack's entry, the print-under-a-driver-lock entry, the shared-counter entry). CP-115 is free. CP-125 Seat J (serial B0: a non-owner CPU's one admitted UART section racing the panic owner's unlocked output). CP-126 Seat N (B-17 boot wait). CP-127 Seat L (a section guard that fails open when it cannot read its own identity; relay 1021's R3.1; Seat L first wrote it as CP-118, which is Seat R's). CP-128 Seat L (a kernel thread stack overflowing into neighbouring heap objects with no guard page; PR #267 or its follow-up). Next free: CP-129. **The PM reads this list before putting any pitfall entry on main, and adds the claim here in the same push.**

**HMP test-key bytes are claimed here before use (2026-12-06).** Seats add new HMP bytes to `tools/xtask` on
unlanded branches, so two can pick the same byte (Seat M chose 0xC0, already Seat D's). Claimed beyond main's
0xBC-0xBF: 0xC0 HMP_TO_CLICK_POINT and 0xC1 HMP_ORIGIN_TO_BROWSER_CLICK (Seat D, browser S3b/S4b), 0xC2
HMP_SUPER_G (Seat M, WM grants). A seat asks the PM for the next free byte.

**Stacked landing batches approved (PM, under J.c.'s delegation, 2026-12-06).** Batches of one may run at the same
time, each on the assembled commit of the PRs ahead of it; a red run voids and re-fires everything stacked on it. The
evidence per PR is the same as a serial landing. Seat P builds it after #182 (8 shards).

The durable layers this file sits on:
- `CLAUDE.md` holds the standing rules;
- `docs/OPEN-THREADS.md` holds each thread's state and history;
- `docs/BACKLOG.md` holds what J.c. wants that no seat has started (mail, news, the read-only system, ...);
- `Plans/DISPATCH-*` and `Plans/RETURN-*` are the dated record, with evidence;
- `Plans/RELAY-QUEUE.md` holds the Codex/DeepSeek relays.

When this file and a source disagree, the source wins. Check the source, then fix this file.

## How to resume as PM (read in this order)
1. This file.
2. `CLAUDE.md`, especially: merge holds, OT-58 landing, cross-family review routing, the prior-art rules.
3. The `OPEN-THREADS.md` rows for the threads below.
4. Open PRs: `gh api "repos/SecondStageTurbine/LogansOS/pulls?state=open&per_page=100"`.
5. Notifications: seats report by scheduled message into the PM session.

## How the PM works (mechanics)
- **Messaging a Claude seat:** a one-shot scheduled task bound to the seat's session (`create_trigger` with
  `persistent_session_id`, `run_once_at` 1-2 minutes ahead; get the time with `date -u -d '+2 min'`). Replies
  arrive as notifications to the PM session.
- **Codex/DeepSeek seats:** append `RELAY <n> | <coder> | <model> | <effort> | <dispatch path> | <section/desc>` to
  `Plans/RELAY-QUEUE.md` on `main`. The runner on J.c.'s PC picks it up. RETURNs come back on `codex/<...>` branches;
  the PM banks them onto `main` and annotates the relay line `**RETURNED <date>:** ...`.
- **Muse (Gwen):** J.c. runs it on a `Plans/DISPATCH-*-muse.md` file and pastes the RETURN to the PM, who banks it
  (no names or personal details from the paste go into the repo).
- **Landing a PR (OT-58):** assemble onto current `main` with `scripts/batch-assemble.sh`, prove tree identity of
  the gated SHA's code subtrees against the assembled tree, check the own-stat and that nothing is deleted, push,
  comment, close. Kernel-touching: full tier on the exact head plus the cross-family review(s).
- **CI capacity:** this public repo runs only on GitHub-hosted runners (never self-hosted: J.c.'s rule, since anyone
  can open a PR here). The limit was thought to be about 20 jobs at once, but on 2026-12-05 05:36 UTC seven runs had
  all 28 QEMU shard jobs running with nothing queued, so it's higher; the wall-clock is the shards themselves (70-120+
  min each). Seat P is splitting 4 shards into 8 by measured time and will report the real limit if jobs queue. A full tier is about 11 jobs, so about two full tiers fit;
  more just queue. `CLAUDE.md`'s "QEMU stagger" paragraph has the rule. The old "2-3 gates" rule applies only to
  self-hosted runners.
- **Before every push to this public repo:** scan for personal details (names other than J.c., addresses,
  hostnames, serials, LAN addresses). Never write the scan's patterns into the repo.
- **No seat waits idle (2026-12-05, after Seat N sat 9 hours on an unqueued review):** every "waiting on review" a
  seat reports must have a relay line in the queue the same turn; check it. Every seat's standing rule: when blocked on
  a review or another PR, take the next rung that doesn't depend on it and say what it's waiting on.
- **LANDING MODE (J.c., 2026-12-05 ~06:50 UTC), in force until the PM lifts it:** no new code PRs; pushes to open
  PRs only to fix a failed review or a red run; seats do no-CI work or idle. Seat P is the exception (#158 shared
  batches, then the 8-shard split). Lift it when the landing queue is down to a few PRs or shared batches land.
  Landing order the PM is working through (updated 14:25 UTC): #171, #138 (704b61da7) and #177 (8808de16b) landed;
  #108 (run 47530371475 running), then #174, #172, #179, #155, then #139/#140/#143, then the quick-tier batch #184/#185/#186/#187/#188. All of those have
  cleared review; each full-alone PR needs its own batch-of-one run on main, one after another, until #158 lands.
  Also queued: Seat K's isolation-notice PR (ready locally on `claude/ot123-isolation-notice-not-driven`), then E1 on
  #168, which depends on it, so the notice lands first or in the same batch. Then Atlas/Depak re-checks, then #169/#170.
- **Decided 2026-12-05 by J.c.: storage on `Unreadable` under OT-132 REFUSES.** On a VT-d image whose DMAR table
  can't be read, storage DMA is refused (no bind, no BME, no Identify) and the reason is held on screen before block
  init. J.c.'s reasons: the failure it prevents is silent corruption, which can't be detected, undone or debugged;
  refusing costs nothing on any machine that boots today; every other driver already refuses there. If a real machine
  with a damaged table ever matters, an override can be added then, deliberately.
- **Commit trailer:** the Co-Authored-By and Claude-Session lines. No model identifiers anywhere in repo text.

## The seats (Claude sessions)
| Seat | Session | Lane | Now |
|---|---|---|---|
| D | `session_01AF7X2LobtALYJHVfZxMPmW` | OT-61, the browser | S2 (#129) landed. Building S3a (the timer-driven redraw and WebRender/SWGL drawing); S3b (the click through the real input route) follows. PM rulings: D1 (b), D2 split. |
| J | `session_01AF7X2KgZgfLkbfBaAaCGDv` | OT-88, Files and the editor | #114 and #110 landed; #102 is in its batch gate. **F1b is #155**, green and in review (relays 462, 463). Now: the C1 clipboard THINK (no-gate), and **carrying #108** (A3p, taken over from Seat I: rebase, full tier, then Janus re-checks guard 2), because A1b (N windows) waits on it. After #155 lands: the files-core handle-model PR (with the E2 reopen leg and the THINK's module number), then the session language to apps, then A1b. |
| K | `session_01AF7X2NsohMH23w2H7FseWC` | OT-123, the Lenovo 80E3 first-try boot (OT-122 inside it) | **Unblocked by J.c. at about 20:10 UTC** (it had been stopped since 14:00 on a denied commit). All its work is pushed: new heads on #139, #140, #142, #143, and the EHCI E0 work opened as #163. Awaiting its report with heads, fix ranges and run URLs. |
| L | `session_01AF7X2LtrdXVmDEFUzWawKC` | OT-125, Arthur acts | THINK landed (#131, in `f988b190`). Building A0a (actions into image A; write mode ON, J.c. said yes), then A3 beside A1. Owns the task half of the model lane (M0). |
| M | `session_01AF7X2L3tLNEaStx1Y3YWrB` | OT-127, the interface | THINK landed (#132, `b2883d52`). J.c. took all five recommendations. Building I0, the Workfield, on `claude/ot127-i0-workfield` (full-alone). Then I5a, a userland latency baseline (quick tier). Seam with Seat L confirmed (Seat L §4b plus the turn number). |
| N | `session_01AF7X2KSUMXMQkiKYxEYsMH` | OT-128, large models (M1) | 2026-12-06 05:05: M1a/M1b/M1c on `claude/ot128-m1-large-models` @ `887568881` (relay 614 F1 closed; relay 622 F2 coverage open: chunked reads). M1d on `claude/ot128-m1d` @ `ea230104` (its order-gate change goes into the F2 re-check). Real 0.5B kill-switch: identical tokens off and on. Next: M1h, a pinned NeoFS model verified by streaming (the hash check runs out of heap on a 639 MiB model); M1 is not accepted until it lands. |
| O | `session_01AF7X2NyWV3HaRmNEaHk4K2` | OT-126, Arthur's voice | **Started 2026-12-04 16:05 UTC** (J.c.: yes to a build seat). `Plans/DISPATCH-2026-12-04-seat-o-voice-audio-r1a.md`: a plan, then R1A (containment and the HDA transport, QEMU). Standing reviewer: to assign when it first reports. |
| P | `session_01AF7X2ND4npNFRxA5WQ4hes` | OT-58 shared full batches; then the property-test pilot | #158 is green and in review (relay 472). **Next, started 2026-12-04 20:40 UTC:** a host-only pilot of property-based tests on our decoders (`Plans/DISPATCH-2026-12-04-seat-p-property-tests-pilot.md`, backlog B-9), from a link J.c. sent. |
| Q | `session_01AF7X2MExsBpdeErmM1R4pD` | OT-129, post-quantum cryptography | **Started 2026-12-04 19:18 UTC.** `Plans/DISPATCH-2026-12-04-seat-q-post-quantum-0b.md`: rung 0b, qualify ML-KEM-768 and ML-DSA-87 (host-only), with the first build-time inventory and the policy seam. Then rung 2a (the signed-manifest contract). |
| R | `session_01AF7X2NrcWAuSzY8qtWR7pG` | OT-131, Wi-Fi on the Zenbook (Intel BE211) | `Plans/DISPATCH-2026-12-05-seat-r-be211-groundwork.md`: host-side groundwork (identity probe, firmware parser, command formats, ring logic, DMA ledger, platform-data audit). Hardware runs later, with J.c. |

Seats A, B, C, E, F, G, H and I are stopped: idle, or at their usage limit since 2026-11-13. Their open work is
listed under "Parked" below. CI capacity allows only two or three full kernel gates at once, so stagger them.

## Reviewers
Four reviewers take relays: **Janus, Chad, Jarvis** (Codex) and **Dexter** (DeepSeek, run through `dsh headless`,
model fixed by its profile). Dexter is a different family from Claude, Codex and Qwen, so he counts as
cross-family for any of them. **Spread the load:** send contained reviews, narrow re-checks and research to
Dexter too, not only to the Codex three. Dexter had no relay between relay 391 (2026-11-10) and 2026-12-04.
J.c. added a fifth reviewer, **Depak** (a second DeepSeek), for the one-reviewer-per-worker pairing. He needs a
worker folder `E:\AI Automation\workers\depak` on J.c.'s machine, cloned from GitHub. Depak and Dexter are one family, so they
never cross-check each other. Note: the runner runs one relay at a time per copy; parallel reviews need one
runner copy per engine (`ONLY=codex`, `ONLY=deepseek`).

### Reviewer pairing (J.c., 2026-12-04: "1 reviewer per 1 worker")
| Worker seat | Lane | Standing reviewer | Family | Why this pair |
|---|---|---|---|---|
| D | browser (OT-61) | Janus | Codex | Already reviewing #129; knows the Servo seams. |
| J | Files and editor (OT-88) | Chad | Codex | Has done F1a's wording and #110's code review. |
| K | Lenovo first boot (OT-123) | **Depak** | DeepSeek | New seat; J.c. to create its worker folder. RNG security still goes to Muse. |
| L | Arthur acts (OT-125) | Dexter | DeepSeek | Agent and tool-calling logic; Muse reads the security rungs (A0, A4, A5, append-only memory). |
| M | interface (OT-127) | Jarvis | Codex | Wrote the July "Intent Field" vision, so he'll see drift from it. A second reviewer reads any design-level departure. |
| N | Arthur on the GPU (OT-128) | **Atlas** | Codex | New reviewer folder (provisional name; J.c. may rename). The always-on box runs only Codex and DeepSeek, so Prometheus (Qwen) can't take relays there. |

**Live since 2026-12-04 07:45 UTC.** Relay 446 (Chad) set the box up: one runner for all engines on the parallel
script, a 2-minute poll, and the `depak` and `atlas` folders (`Plans/RETURN-2026-12-04-relay-446-box-setup-chad.md`).
Different reviewers now run at once; each reviewer still takes one relay at a time. Route each seat's reviews to its
standing reviewer from here on.

**The box's source of truth matches:** the private repo's `scripts/m910q/ops.sh` describes the new layout as of its
`main` @ `ae2217a1` (pushed 2026-12-04 on J.c.'s say-so: one runner for all engines, a 2-minute poll, `restart` moves
the runner's clone to `main`, `CODERS` includes `depak` and `atlas`). It is sandbox-tested only; it hasn't run on the
box. The PM session still can't dispatch the "M910q ops" workflow (the private repo was renamed, and attaching it
with API access was denied), so relay 446 does the first setup.

**Muse stand-in (J.c., 2026-12-04):** when a security review is due and J.c. is away, send it to a DeepSeek reviewer
or to a Codex reviewer on Daybreak Blue (`CLAUDE.md` has the rule). Stand-in reviews so far, to list for J.c.: relay 459 (#138, Chad on Daybreak Blue); relay 463 (#155, Janus on Daybreak Blue).

## Relays (Codex/DeepSeek)
**Next relay number: 518.**

| Relay | Coder | What | State |
|---|---|---|---|










| 509 | Prometheus (J.c.'s local Qwen) | Backlog B-4, AMD-Vi research | waiting for J.c. to start it |
| 510 | Prometheus | Backlog B-1/B-2, mail and news research | after 509 |





Relays 441-517 returned and are banked; the relay queue has each verdict.

## PRs in flight
Landing needs a batch run on the assembled tree (`CLAUDE.md`, OT-58). These three are `full-alone`, so each is a
batch of one, and they go one after another, because each landing moves the base. **#129 landed as `23873a79` (10:00 UTC) and #114 as `bd97983d` (12:15 UTC). Now the quick batch 141/144/145; next, in priority order: #138 once reviewed (Seat M waits on it), the quick-tier four as one batch once reviewed, #133, #110, #134, #140, #143, #139.**
Dispatch the next the moment the previous lands:
`gh api -X POST repos/SecondStageTurbine/LogansOS/actions/workflows/ci.yml/dispatches -f ref=main -f 'inputs[tier]=full' -f 'inputs[batch]=<PR>'`.

| PR | Lane | Head | State |
|---|---|---|---|
| #134 | OT-127 I5a latency baseline | `0fc343ad` | **Cleared** (Dexter 449; his three notes applied, accepted by the PM without a re-check). Rebased on #133, 4 shards green (run 47437439169). In the landing queue after #108. Baseline on the CI runner under emulation: p50 117 ms, p99 119 ms. |
| #138 | OT-125 A0a | `6c22bdcd` | **Fixing, round 6** (Dexter 515): settle the owed reply before every blocking step in image A (the yield-focus resume and the destroy wait), as the client table already does. Chad 514 PASS. **Seat M's I1b waits on it.** |
| #150 | OT-125 `Picker::view()` for Seat M's glass picker | `f988418c` | Stacked on #138; waits for #138 to land, then rebases and gets its review. |
| #108 | A3p, the WM's parked loop (Seat J carries it) | `e659885c` | **Batch red** (run 47467086451, cancelled once shard 3 failed): its own `desktop_apps_reuse_boot` failed 4 attempts with "A3p CP-61: no kernel wake on gen 1's keys", the step-2 error Seat J saw in CI before but not locally. Its PR run had passed. Back to Seat J: a real race, intermittent. **Now running: the shared batch #142 + #163 + #175** (run 47478290970). |
| #157 | OT-126 R1A, HD Audio containment and command transport (Seat O) | `f1f85070` | Open; waiting for the seat's report. |
| #158 | OT-58 shared full batches (Seat P) | `ea0f2376` | **Fixing** (Janus 472): the kernel test harness and `tools/xtask/` go back to `full-alone`. |
| #162 | OT-129 rung 0b, ML-KEM-768 and ML-DSA-87 for userland (Seat Q) | `8a526fc9` | Open; waiting for the seat's plan and report. |
| #171 | OT-123 machine-wide device-isolation state (Seat K) | `b99b0336` | **Cleared and green** (Atlas 505, Chad 506; run 47461660845). Next after the #142+#163+#175 batch. |
| #172 | OT-131 BE211 groundwork (Seat R) | `8e0db9cf` | **Fixing** (Jarvis 511): the probe's COMMAND write must not clear PCI status bits; validate the whole embedded PNVM stream; the DMA counts as conditional until justified. Dexter 512: probe safe; the photo table needs one ambiguity fixed and three rows added. |
| #175 | OT-131 the pinned Intel BE211 firmware (Seat R) | `e8fde2cc` | PM-verified: the SHA-256 matches the fact-check's independent fetch; full licence, provenance, nothing loads it yet. Quick tier: lands in a shared batch with #142 and #163. |
| #176 | OT-131 BE211 DMA arena design (docs, Seat R) | (docs) | **Revising** (Depak 513: 5 of 6 fail). Its main finding opened **OT-132**: USB is never fenced under VT-d and `vtd` is in no product image. |
| #163 | OT-123 EHCI E0 (Seat K) | `d4a7e839` | **Cleared** (Atlas 502), quick tier green. Quick-tier: batch it with #142. Then E1-E3 rebase onto it. |
| #168, #169, #170 | OT-123 EHCI E1, E2, E3 (Seat K) | `4f76b84d`, `e586cbf9`, `20da8276` | E1: all fixes but the isolation-state gate pushed (fenced buffer pointers, fatal status stops the controller, pages kept for the controller's life, the 64-bit layout bug fixed); quick tier running. The gate and the re-checks (Atlas, Depak) follow its rebase after #163 and #171 land. E2, E3 after E1. |
| #166 | B-9 property-test pilot (Seat P) | `5173fe4d` | Open; waiting for the seat's report. |
| #174 | OT-61 S3a (rebased; replaces #151) | `bfcaa71f` | **Cleared and green** (run 47469575395). In the landing queue. S3b follows once it lands. |
| #140 | OT-123 `cpu:`/`fb:` lines | `c7932ceb` | **Cleared** (Depak 483). In the landing queue. |
| #142 | OT-123 HPET 32-bit | `6901104d` | **Cleared** (Chad 482). Quick tier: can share a batch with #140 once Seat P's change lands, else alone. |
| #143 | OT-123 PS/2 mouse | `3cff98d2` | **Cleared and green** (Janus 503; run 47454413816). In the landing queue. |
| #139 | OT-122 seed path (OT-129 rung 0a) | `7a967c84` | **Cleared and green** (Jarvis 498, Dexter 499; run 47455350089). In the landing queue. |
| #155 | OT-88 F1b (Files as a desktop app) | `e70d9fe9` | **Cleared and green** (Chad 494, Janus 504; run 47458891013; body corrected). In the landing queue. Seat J opens the .arthur gate PR next. |
| #177 | The kernel gate for Arthur's private tree (Seat J) | `2b9aef9b` | **Fixing (tests, not enforcement)** (Jarvis 516: no access bug found; missing kernel-behaviour tests, the ENOSYS sweep, the concurrency table, the binding bytes; the image-plan pairing with the Files flip after #155). Dexter 517 **PASS** (security, with notes). AAG at landing. |
| #136 | OT-128 THINK | `90800040` | Its test-weakening guard failed. Waiting on Seat N's report. |

Landed 2026-12-04: #165 (the no-IOMMU rule in the Lenovo THINK and runbook, docs), #133 (the Workfield, `e012d2f9`, 22:12 UTC), #154 (`arthur-view-core`, `51789ff3`, 20:05 UTC), #161 (Seat M's Home and Spine note, `f3881a96`), #156 and #160 (two design docs: the clipboard, the kernel gate for Arthur's private tree; `74ffc961`), #102 (the tick diagnostic, `5c701c5c`, 17:55 UTC), #148, #149 and #159 (three design docs: the AVM2 seam, EHCI for the Lenovo, Arthur acts A0b-2; `85858836`), #110 (the persistence area on the boot stick, `ad19d18a`, 15:46 UTC), #141, #144 and #145 (three Lenovo fixes, one shared batch, `5746f08c`, 13:58 UTC), #129 (browser S2, `23873a79`), #114 (Files core, `bd97983d`), #132 (interface THINK), #130 (Lenovo THINK), #131 (Arthur acts THINK), #135 (parallel relay runner), #137 (J.c.'s answers in the Arthur THINK), #146 (the Lenovo runbook), #147 (the I1 design).

**The landing queue is the bottleneck.** About a dozen full-alone PRs are open (#114, #110, #102, #134, #152, #138, #133, #151, #140, #143, #139, #153), at about two hours of batch run each, one after another. Proposal for J.c.: let full-alone PRs that don't touch the SMP core share a batch of up to four (the batch run still tests the composed tree on all 4 shards, and the bisect legs find the owner of a red); SMP-core PRs stay alone. It needs his OK and a change to the plan job.

### Parked (no active seat; pick up when a seat frees)
- **#108** A3p, the WM's parked loop: head `6994b632`. **Now carried by Seat J (2026-12-04).** Ready for Janus's narrow re-check of relay 412's guard 2
  (Seat I's last note, 2026-11-13).
- **#115** OT-101, NeoFS's namespace lock: head `f3a11ee9`, after the PM backed out a change that reddened shard 4.
  Needs a fresh full-tier run and a rebase.

## J.c.'s decisions on 2026-12-04 (newest last)
- Bought the Lenovo 80E3. One dedicated seat (K) makes the first boot work. A non-RDRAND seed path is in scope.
- USB 2-only ports: build EHCI. The Lenovo's internal disk may be overwritten.
- Start the Radeon research (OT-124). Ship AMD's GPU firmware, video decode and encode included.
- The project had drifted toward catch-up apps: start Arthur acts (OT-125, Seat L), Arthur's voice (OT-126) and the
  interface (OT-127, Seat M).
- The windowed desktop and typing stay first-class. Muse's layered memory is the model for Arthur's memory.
- Keep this PM state file.
- Start Arthur on the GPU (OT-128, Seat N). One standing reviewer per worker seat; Depak joins as a second DeepSeek
  reviewer.
- Interface: all five of Seat M's recommendations (Q1-Q4 option A; Q5 yes, the file picker is the grant).
- Arthur's memory gets a second layer: human-shaped recall (episodes, forgetting by use, spontaneous recall,
  significance, recombining consolidation) on records that never rewrite themselves. In Seat L's dispatch as A2b on.
- The kernel enforces it: Arthur's memory records are append-only to Arthur (append and read, never modify or
  delete); only the owner can make Arthur forget. Muse reads it.

### J.c.'s answers to the overnight questions (2026-12-04)
1. **Write mode: yes.** Arthur creates and writes documents through the permission prompt, with undo. "That should be
   obvious, especially when I said, 'Arthur, pen the book'."
2. **Conversation log: yes.** Dated, encrypted, searchable, on the machine; he can read and delete from it.
3. **Consequential acts: an explicit instruction is the consent.** "If I say 'hey pay for this' then that should be
   automatically assumed that yes pay for it." So when the owner himself directly tells Arthur to pay, send, delete,
   submit or enroll, Arthur does it without a second prompt. Arthur still asks when:
   - the act wasn't what he explicitly asked for (Arthur reached it on its own inside a wider task);
   - a material detail differs from, or wasn't in, what he said (which item, how much, to whom);
   - the instruction didn't come from the owner on the trusted channel (text on a web page never counts).
4. **Larger model: yes.** "The hope is that our OS is going on capable machines… we are just testing on old cheap
   ones because of funds." Design for capable hardware; keep the small model for quick replies.
5. **The vault unlocks at sign-in**, "as long as he knows it's me": the unlock is tied to the owner's authenticated
   sign-in, not to a wake word or to mere presence.
6. **RDRAND on the Lenovo: the PM's recommendation.** Mix it in, don't credit it.
7. **"Atlas" stays** as the fourth Codex reviewer's name.
- **16:05 UTC:** yes to a build seat for the voice lane (Seat O). Yes to full-tier PRs sharing a landing run when none touches the SMP core (Seat P builds it). **Muse is the last option:** security reads go to a DeepSeek reviewer or a Codex reviewer on Daybreak Blue first (`CLAUDE.md`). **Audio on a machine with no IOMMU: approved** ("works with a notice"); the rule is in `CLAUDE.md`'s I-14 section, and Seat O's dispatch is amended.

## Open questions for J.c.
**Answered 2026-12-05:** Intel's Wi-Fi firmware may ship under the AMD rule (`CLAUDE.md`); J.c. has the AX88179 USB-C Ethernet adapter and the MT7601U dongle for the first Zenbook network run.
**Decided 2026-12-05 by J.c.:** `iommu-not-driven` runs like no IOMMU (fenced arena plus the notice), until OT-132 and the AMD-Vi work close; revisit when either lands. `CLAUDE.md` has the rule.
None waiting (2026-12-04 16:20 UTC). J.c. started OT-129 (post-quantum cryptography) at 16:50 UTC. **He said at 18:20 UTC not to ask him its decisions: take the recommendations, decide by the vision, tell him afterwards** (`CLAUDE.md`, "Decisions the PM takes on the recommendation"). Answered today: audio with no IOMMU (approved, with a notice), a voice build seat (yes, Seat O), shared landing runs (yes, Seat P), Muse as the last option. For his list, the security reads done by stand-ins: relays 459 and 465 (#138, Chad; both found real defects), 463 (#155, Janus).
 Expected later: from relay 443, which voice; from Seat N, which route to a faster Arthur.

**Finding returns: sweep for unbanked RETURN files, never diff branch snapshots (2026-12-06).** The snapshot watcher
missed five returns (569, 572, 590, 602, 606), pushed 00:14-01:23 UTC while no watcher held a baseline. The check now
is: every `codex/*` and `deepseek/*` branch carrying a `Plans/RETURN-*.md` that isn't on `origin/main` is an
unbanked return. Run it at session start, after every restart, and in the background loop every few minutes.

**Stacked landings hold main (2026-12-06):** while a stacked run is pending, no docs push to main (relays queue through main, so reviews stall too). Stack only when the batches are likely green, keep stacks short, and keep pending docs commits in a local worktree to push when the stack lands or is voided. The first stack (#140/#143/#157) was voided by #140's size-budget failure.

**Landing commits must be unsigned (2026-12-06):** the PM's environment signs commits by default, which changes a landing commit's SHA; batch-assemble's commit must match the runners' unsigned one or every run stacked on it is void (#143 was voided this way after #140 landed signed as `97b022ab8`). The land worktree has `commit.gpgsign=false`; Seat P is making batch-assemble force it.

**Holding a queued relay (2026-12-06):** a `HOLD` word in a RELAY line does not stop the runner (relay 630 ran anyway). To hold one, move the line out of the queue into a `Held relays` note, and put it back when ready.

## Finish line for landing mode (2026-12-06, J.c. asked for a clear "done")

**Done means:** every item below has landed on main (or is parked here with a reason J.c. has seen), landing mode is
lifted, and the PM tells J.c. in one message: "Everything you asked for is landed." New work the seats start after
this list was written is not part of it; it goes into the normal flow.

**J.c. asked to be told when #182 and when #191 land (2026-12-06):** message him each time.

**A. Open PRs that are reviewed and green, in landing order:** #179 (landed), #182 (landed 03:15 UTC as `c74f24446`; landing runs are now 8 shards), #189 (landed 04:29 UTC as `4bf73833c`), #191 (landed 05:41 UTC as `0ff2e6f01`), #157 (landed 07:22 UTC as `e82a907c2`), #140 (landed 08:3x UTC as `97b022ab8`), #143 (re-fired alone, run 47629180380), #162 (conflicts with main; Seat Q rebasing), #140 and #143 (Seat K: #140 crosses the kernel .text size budget by 5,184 B; raise in #140, then re-fire both stacked),
#162, #136, #158, #192 then #168 back to back, #183 (cleared at `116fb528`; its run is the last step), #172 (green on 7040e449), #178 OT-133 (cleared; head `0e8dd2a61` on #189; held until Seat L finds why login_arthur_permission timed out once at boot 1 step 12 after an action-log rotation, run three times on plain main).

**B. Open PRs still needing something:** #166 (drop the pilot folder), #169 and #170 (cleared at `2bb931061` and `0675e70a3`, relays 649/656/661), plus the cleared timeout halt `eaa73d61b` and E11 `bb7bc64e9` stacked on E1, the quick batch #184-#188 (smoke
runs), #134, #150, #173, #115 (state to be checked).

**C. Reviewed work waiting to open as PRs:** audio R1B and R2A, browser S3b, S4a (cleared at `2366d9f7`, relays 572/619/627), S4b (cleared at `9e33b44c` on S4a, relay 631), the #177
follow-ups, the action-log fix, the WM forward-log fix, OT-129 rung 2a, app hues (cleared at `13a00f97a`, relay 616) and its wiring stacked on it (cleared at `36da9d45a`, relay 623), R14 (cleared),
files-core handle model (cleared at `682fe6ce4`, relay 617), C2 (cleared), Seat J's session language (cleared), Seat N's AVX2 census (cleared), Seat J's editor catalog (cleared, relay 621; head `71aeed8c9` with the wording change), Seat M's WM grants (cleared at `e532508a7`, relay 613), Seat M's Workfield contrast KAT (cleared at `120c9e284`, relay 635), Seat J's A1b window set, frost and compose plan (cleared, relays 633, 638, 643), Seat J's C1 clipboard host half (cleared at `416275e62`, relay 645), Seat J's E3 editor clipboard (cleared at `32a5c126d` on the catalog, relay 651), Seat M's I1b picker glass host side (cleared at `c30e009c3`, relay 618; README section merges with the app hues one) and its RT form stacked on it (cleared at `95d640f7d`, relay 625).

## Paused-seat states, 2026-12-13 16:20 UTC (everything below is pushed; nothing is local-only)

- **D:** #235 K1 at `b12528b7d`, CI run 49131733941 running, relay 1019 queued. #253 green, in the saved chain order. Old S3b worktree saved as `backup/s3b-click-local-head` `9376b4864` (two commits) and `backup/s3b-click-staged-snapshot` `a06f00117` (staged state, unreviewed).
- **J:** #250 unchanged; serial B0 cleared at `2e1bdf12d` (PR after #250 lands); print-sites build `e2f368895` with relay-1016 test fixes in progress on `claude/print-sites-build-r1016-wip` `e469deb72` (clippy, gate-plan test and neo-test clippy sets still owed).
- **K (still working, Monday only):** EHCI summary truth `claude/ehci-summary-truth` `0da8c5555` (relay 1018 out); DMA arena below 4 GiB in progress; B-23 split and the boot-check PR (`claude/lenovo-image-boot-check` `ae838512c`) held; #256 green.
- **L:** B-22 `claude/b22-elf-heap-window` `98237fdde` (two guest cases added; highest segment of 45 programs 0x5c17000; sweep rerun, close-gate and PR owed); primitive round 3 done at `claude/irq-window-primitive` `d5dcbe10e` (range not yet sent; next review on a different model); MAP_REGION note complete at `05f9fc791`; revoke check `claude/ot125-a0b2-check4` `a700c7a98` waits on the interface PR.
- **M:** combined interface branch `claude/ot127-interface-combined` `fe61d97c3` (no grants view; light check then PR); grants view on `claude/ot127-grants-view` `692c5142c` with its acceptance list; #254 in the saved chain order.
- **N:** B-17 fix `claude/b17-boot-wait` `b6809191d` (fallible park plus discriminator) and docs `claude/b17-boot-wait-design` `a7a14e276`; round-2 QEMU stopped after 29 results; 12 smokes, tick_preempt_ring3 and controls, close-gate owed; wants a pitfall number (next free CP-126).
- **O:** not yet reported at the time of writing; had the re-arm build released and the codec-identity redesign note to write.
- **P:** retry visibility cleared, rebased to `backup/neo-test-retry-visibility` `01f462314` (close-gate on the rebase and PR owed); kind check cleared at `44fb9fdce` (rebase and PR after the closure PR); bodies on `backup/seat-p-pr-bodies` `2c9e8cd9a`; gate-plan proposal: also take the cfg features of the items enclosing each changed hunk.
- **Q:** 2b.3 stack swap built on `claude/ot129-pq-2b-3a` `226d3e9e8` (range `3bcee89b2..226d3e9e8`; final regression pass, host tests and report owed; kill-switch byte-identical to main in four kernels per the seat); write-guard build NOT started (design at `0d061133f`; J.c.'s decision to record, lazy-witness model first).
- **R:** secret-pages build `claude/ot131-secret-pages-build` `b4569d5e3` has an INTERMITTENT FAILURE (a quarantined frame read non-zero twice in four runs; two hangs in L8; suspected free while quarantined; diagnostic in place) and much still unbuilt; #255 in the saved chain order; scan stack `225182494` waits on #255; firmware-workflow section not written.

### Queued for resume: Rattle parser test for Seat O (J.c., 2026-12-20)

J.c. asked for this to be queued, not started. First assigned to Prometheus; Prometheus is down, so J.c. said to use someone else. It goes to Seat O, after its codec-identity redesign note; if O is busy on resume, the first free Claude seat takes it. The PM sends it by seat message on resume (host-only, no QEMU gate, no runner time).

- **Task:** prove one small byte-format parser of ours (first choice: the `.neom` v1 header reader, checked against ADR-028's worked byte example) in Rattle (`github.com/anthropics/rattle`, Apache-2.0) on x86-64 Linux.
- **Report:** build and proof effort in cycles, what the proof caught that our hand-laid byte examples do not, what it cannot express, and whether Rattle has gained a freestanding target.
- **Limits:** research only. Nothing from Rattle goes into the kernel or the product build. It is a research preview with known holes, has no freestanding target, and builds with Bazel. Nothing is filed upstream.
- **Not yet written:** the seat message. Rattle ships two Agent Skills in its `skills/` folder; the seat loads them for the test only.

### Queued for resume: DeskDive design read (J.c., 2026-12-23: "we can definitely learn from this")

Not started. `github.com/lymvista/DeskDive` is a Rust desktop-control agent for Linux, macOS and Windows (MIT OR Apache-2.0, version 0.x, its speed figures are self-reported). We cannot run it: it sits on X11, Wayland, macOS and Win32 interfaces we do not have. The read is for design only.

- **Seat:** Seat L, after the revoke work (it owns the OT-127 interface); else the first free Claude seat.
- **Deliverable:** a THINK under `docs/` that, for each idea below, says whether our assistant's action path already does it (with `file:line`), partly does it, or lacks it, and proposes at most three changes ranked by value.
- **Ideas to check:** (1) a risky action waits for a confirm that only real physical input can give, never an injected event or the assistant itself; (2) physical input always takes control from the assistant at once, with a measured stop time; (3) held keys and buttons have a hard time limit and a guaranteed release; (4) each action records one of five outcomes (not sent, already true, sent, partly sent, uncertain), kept apart from the later check that it worked; (5) the assistant's own overlay is left out of the frames it sees; (6) a per-app exclusion list blocks screen and text reads; (7) one model role is required and the rest are optional; (8) a plain table of what data leaves the machine in each mode.
- **Limits:** no code copied without a licence note in NOTICE; nothing filed upstream.

### Research resumed, 2026-12-23 14:50 UTC (J.c.: "resume all of our thinks and research and lookups")

Thinks, research and lookups only. Builds, QEMU runs, CI gates, review relays, the landing chain and the hourly check stay paused. Prometheus is down, so its two research relays moved to Claude seats. Messages sent:

| Seat | Item | Branch for the result |
|---|---|---|
| O | codec-identity redesign note, then the Rattle parser test | `claude/rattle-parser-test` |
| L | DeskDive design read | `claude/deskdive-design-read` |
| R | firmware-workflow design section (J.c.'s yes of 2026-12-13) | the seat's design branch |
| K | B-4 AMD-Vi research (was relay 509) | `claude/amd-vi-research` |
| J | B-1 mail and B-2 feeds research (was relay 510) | `claude/mail-feeds-research` |

Not sent: OT-124 Radeon research (state unknown to the PM after the container loss; check before assigning). Seats D, M, N, P and Q hold only build work, so they stay paused. The PM's personal-details scan script was lost with the container and must be rebuilt before any larger push.

### J.c.'s decisions, 2026-12-23 (his words: "yes to both, physical-input rule and Super+Escape")

From Seat L's DeskDive read (`docs/THINK-2026-12-23-deskdive-design-read.md` on `claude/deskdive-design-read`, head `cc2e41e8a`):

- **Proposal 1, YES.** A new ledger invariant: in a product kernel only a hardware input driver produces an event on the input route. Guard: a host lint on the callers of `route_event`, and a product-build check that the test injection syscall is not dispatched. Any future non-physical source (remote desktop, on-screen keyboard, switch access) must mark its events, and the picker, the confirm and the lock refuse marked events.
- **Proposal 2, YES, chord Super+Escape.** An owner stop for Arthur: revoke every cap lent to Arthur and park its task without locking the screen; a new revoke reason; a QEMU scenario that measures the stop time, with a control that must fail.
- **Proposal 3** (split an action's outcome from its check in NAL1) needs no decision; byte-oracle rule applies.
- **Also taken by the PM (J.c.: these are not his to decide):** the Wi-Fi dongle image exists only as a workflow artifact, never a release; a changed firmware licence text is read by the PM and goes to J.c. only if the terms get stricter (Seat R, section 1.4 of `docs/DESIGN-2026-12-13-mt7601u-lenovo-lease.md`, head `32084bf88`).

All are BUILDS and stay queued until J.c. lifts the build pause. Research back so far: L (DeskDive), R (firmware workflow), K (AMD-Vi, `claude/amd-vi-research` `ec33c4313`: the G50-45 has no IOMMU; QEMU 10.2.3 `amd-iommu` needs `dma-remap=on` plus a positive control; the spec PDF must be re-read raw before any driver code). Still out: O, J.

### Mail and feeds research back; J.c.'s decisions, 2026-12-23 (his words: "use Fastmail for the test account, skip Google and Microsoft")

Seat J, `docs/THINK-2026-12-23-mail-and-feeds-research.md` on `claude/mail-feeds-research`, head `56d2ffc18` (docs only; no RFC read raw because the seat's network refuses the RFC hosts, so the note states no wire format).

- **J.c.: the first real mail account is Fastmail (app password).** Google and Microsoft sign-in are skipped: no OAuth client registration, so slice 7 (OAuth) is off the plan until he says otherwise.
- **PM calls (the seat's recommendations, told to J.c.):** plain text only in v1, HTML display later; a confirm on every send with no "don't ask again"; manual server entry first; ActivityPub and Matrix stay out until mail is done; the mail cache is encrypted in the app; certificate checks use the RTC with a build-date floor; crate commit SHAs are added before slice 1 vendors anything.
- **Owed before any mail protocol code:** allow the RFC hosts for the research seats so the standards are read raw (an environment change; J.c. approves it at the prompt).
- Feeds first: slices 0 → 1 → 2 → 3 are the cheapest end-to-end proof. All builds stay queued behind the build pause.

### Veilid design read back, 2026-12-23 (Seat Q)

`docs/THINK-2026-12-23-veilid-design-read.md` on `claude/veilid-design-read`, head `0c55450f2`. Veilid pinned at `afc3f13582848d8c01fe56de12ce3088baa949e1` (veilid-core 0.6.0, MPL-2.0). No port recommended (about 20 to 45 cycles, two kernel-touching steps). Ranked adoptions:

1. Tag the three stored formats that still name no hash algorithm (NeoFS checksums, the install bundle's digests, the action-log chain), able to hold old and new side by side during a change. Formats and I-12: **J.c. 2026-12-23: "yes, have a seat write the tagging design note".** Seat Q writes `docs/DESIGN-2026-12-23-hash-algorithm-tagging.md` on `claude/hash-tagging-design` (design only; the format changes are builds, queued behind the pause, and come back to J.c. with their open questions).
2. For OT-42, model the sync record on Veilid's (owner key, schema, per-device slots, signed and sequenced), with no DHT. Goes to J.c. when OT-42 opens; deferred.
3. Per-source rate control and timed bans for anything that listens: PM-level, added to the robustness plan, low priority until something listens beyond loopback.

Veilid refuses predominantly machine-written contributions; nothing of ours goes upstream. Research still out: Seat O (codec-identity note, Rattle test).

### Build window 2026-12-23, 16:30 to 17:30 UTC (J.c.: "Unlock everything, and let's build for 1 hour. Pause right around 12:30, but don't leave any midwork unfinshed.")

**State after the window: PAUSED again.** All ten seats reported, pushed and are holding. The hourly check stays disabled.

**Landed on main (OT-58 stacked runs, each green with a clean landing check):** #236 `94c1616b1` (window manager: Arthur stays in front from his yield until Home resumes), #252 `eba817673` (pipe_park_kill), #253 `cb077ef5c` (mem_quota), #254 `742a4222d` (drag performance test judges the mean frame), #250 `eb4957dc9` (serial probe and print timing; its test-weakening guard hit was real and fixed by naming the file-wide allow in the PR body, Seat J).

**Also landed, 20:45 UTC:** #249 `78ccaefe2` (Seat N, tick-preempt test made hermetic; run 51416592566) and #259 `6b12e996c` (Seat P, retry visibility; run 51416617822, stacked on #249). Seven PRs landed from the window; the landing queue is empty. **A stacked run must name every run of the stack it was fired in; runs 51408806184, 51412433817 and 51412575706 named only part and were void (PM error).** The landing scan flagged the loopback address in #259's tests; it is not a personal detail and the scan now skips it.

**Needs a seat next window:**
- #260 (Seat M, combined interface, head `9ea49a29e`): PR run 51387152501 failed `login_windows_open_with_yield` 4 of 4 in shard 7 (`FILES open-with status=44` never appears). Real; Seat M. #260 also depends on #238.
- #238 conflicts with #236 (both window manager): rebase onto main.
- #235 K1 (Seat D; four-CPU run 49131733941 green) does not merge onto what landed: rebase, then its own run.
- Not opened because each starts a full run: Seat K boot check `claude/lenovo-image-boot-check-r1` `f6f8db882`; Seat L B-22 `claude/b22-elf-heap-window` `72876c9c4` (35 of 35 at four CPUs; body on `claude/pr-bodies` `42750332e`).

**J.c.'s decision, 2026-12-23 (his words: "yes, take all five recommendations")**, on section 9 of `docs/DESIGN-2026-12-23-hash-algorithm-tagging.md` (`claude/hash-tagging-design` `0d6349df1`, Seat Q):
- Q1: no NeoFS format change now; the spec says v1 = BLAKE3; superblock bytes 136..140 are reserved; built only when the guard is open for the write-guard build.
- Q2: the guard's two seals are tagged in that same change.
- Q3: the action log gets its version bump now. Q4: a new file, the old one frozen. Q5: the old file is kept.
- Q6 (PM call): identifier `0x0402` (BLAKE3) may land ahead of the OT-129 branch.
- Build order: action log v2 first; install bundle after 2b.3; NeoFS only with the guard open.

**Seat results (branches, not on main):**
- R: the secret-pages intermittent failure is a test-harness bug (`release_quarantine` freed the frames and left the run record set; the next leg matched the stale record). Fixed at `claude/ot131-secret-pages-build` `1b54dd428`, note `docs/NOTES-2026-12-23-secret-pages-l8-diagnosis.md`; falsification test done; 15 local passes, 4 on four CPUs. Remaining legs held.
- Q: 2b.3 stack swap `claude/ot129-pq-2b-3a` `2ad7d23ca`, 18 of 18 local scenarios; relay 1026.
- O: Rattle parser test `claude/rattle-parser-test` `d4fa3ab4a`: do not adopt. It showed ADR-028's first example repeats values, so a field swap passes; fixed on `claude/neom-adr-oracle-test` `f14befa47` (second example, byte tests, negative swaps; relay 1025). **PM ruling:** string offsets are relative to the string heap as the field tables and both programs have it; the ADR's global clause is corrected (docs). The distinct-non-zero-field rule is now in CLAUDE.md. Also: codec-identity redesign note (relay 1023), HDA re-arm fix (relay 1024).
- J: print-sites `claude/print-sites-build` `8f038099a` (relay 1022); B0 PR and print-sites PR follow #250.
- L: primitive round 3 (relay 1021).
- K: B-23 PR 1 `claude/usb-control-identity` `fe9698f0c` (owed: race write-up, discriminators failing on main, relay 1015 F2, size delta).
- N: B-17 `claude/b17-boot-wait` `38c821292`, design `3ca2221e4`; 6 of 12 smokes run and pass; CP-126 claimed (**next free: CP-127**).
- P: handle-kind check `backup/syscall-kind-check` `fe3647bbc` (PR after the closure PR); gate-plan note `backup/gate-plan-enclosing-cfg-note` `796dfaaf7`. **PM call:** yes, a changed scenario over the quick budget gets a loud job-summary line.

**Boot time (J.c.: 128 s "is not good").** Seat K's breakdown of the emulated, contended run with the evidence holds on: Home ready at 119.8 s = firmware 5.1, bootloader loading about 740 MB 26.5, kernel init 1.5, model digest 7.8, model build 7.9, USB input wait 5, two evidence holds 60, session to Home 5.1. No phase has been measured on real hardware. Queued builds (PM call): start the session before the model preload, with the old order as the kill-switch; per-phase boot timings on the on-screen summary; later, load the model from disk after install.

**Relays queued:** 1021 to 1026. Next number: **1027**.

### Review box fixed; relays 1021 to 1026 returned, 2026-12-24

**Cause:** the Codex CLI's refresh token for the box's review account was revoked; every relay failed in seconds and each was given up on after three tries. The runner itself was alive. **Fix (J.c., 16:50 UTC):** as the review account, put the runner's PATH in the shell (Codex lives under the account's `.local/node/bin`, which a login shell lacks), `codex logout`, `codex login --device-auth`, then remove `tries-<id>` for the skipped relays in the workers folder's `.relay-runner`. The runner's log is `.relay-runner/log` there. Two old relays for a reviewer with no folder on the box (559, 560) are retried every cycle and are noise.

**All six returned within the hour; none clears. RETURNs banked under `Plans/RETURN-2026-12-23-*.md`:**
- 1021 primitive r3 (Seat L): OPEN. New R3.1 is a regression with the primitive off: the log sink's readiness gate sends stage-only logging down the blocking path. The comparator still has false equalities.
- 1022 print-sites (Seat J): OPEN on 9c (exact event and principal checking). Item 12 (a source scan for a print under a lock) was the PM's own addition to the checklist, not a claim of the branch; **PM call: not required for this PR, recorded as a backlog candidate.**
- 1023 codec-identity redesign (Seat O): changes required (interrupt-off bound; the control contradicts the shared counter).
- 1024 HDA re-arm (Seat O): FAIL (cross-CPU status handoff, model, scenario oracle). The mask race itself is closed.
- 1025 byte tests (Seat O): one missing assertion; otherwise PASS. String offsets relative to the heap confirmed.
- 1026 2b.3 stack swap (Seat Q): FAIL on the depth checker (F1 to F3) and validation; the swap code itself passes.


**Answers, 2026-12-24 (Seats L, J, O, Q woken by J.c. to answer their findings only):**
- Seat O, 20:13 UTC: 1025 answered on a NEW branch `claude/neom-adr-oracle-test-2` `9e29531f6` (rebased; the old branch stays at `f14befa47`), re-check is relay 1027; 1023 note revised at `adb737f14`, re-check is relay 1028; 1024 plan at `claude/ot126-hda-rearm-race` `f7a2989ac`. **PM call on the plan: build it.** FAIL 4 (model) and FAIL 5 (scenario credit) are fixed in this change; FAIL 2 (exactly-once status delivery across CPUs, already so on the base) is split out as backlog **B-28**; the change claims the mask race only.
- Backlog numbers: B-27 is PR #235's, B-28 the HDA status item, **B-29 Seat J's print-under-lock source scan; next free B-30.**

- Seat J, 20:22 UTC: 1022 item 9c answered at `claude/print-sites-build` `c114d8d34` (rebased; range `6dbb0c88a..c114d8d34`), re-check is relay 1029. Its close-gate fails on one host test only: `shard_weights_are_measured_seconds` (558 of 622 scenarios measured; `tools/xtask/data/shard-timings.tsv` unrefreshed since 12-05, nothing regenerates it). Seat P woken (J.c. approved) to write a refresh script, refresh the table from ten green runs and open a tooling PR.

- Seat Q, 20:43 UTC: 1026 answered at `claude/ot129-pq-2b-3a` `5beaa88e9` (range `2ad7d23ca..5beaa88e9`; 23 of 23 local scenarios), re-check is relay 1030. **Seat Q stopped on a design question, as told:** the honest depth checker exits 1 because five interrupt entries cannot be bounded (the timer, the reschedule IPI, AHCI MSI, and in product xHCI MSI and I2C HID): the timer's handler runs the scheduler, which reaps, frees and logs (recursion in the frame allocator, drop glue, serial print, BLAKE3; indirect calls). This is main's code and runs on every 32 KiB thread stack today; it is not introduced by 2b.3. Bounded: both signature-check chains (94,688 of 262,080 bytes), the hashing's caller chain (8,743 of 32,768 bytes, product), six interrupt entries. Four ways forward in section 9.3 of the seat's RETURN (bound the handlers; a separate interrupt stack; a run-time budget in the entry stub; accept the residual). **With J.c. for a decision; PM recommends a separate per-CPU interrupt stack as its own OT, and landing 2b.3 with the residual stated.** The write-guard build stays unstarted.

- Seat O, 20:48 UTC: the 1024 plan is built at `claude/ot126-hda-rearm-race` `30361ad4e` (range `a96f0e50b..30361ad4e`, on #231's head; close-gated; three local scenarios 3 of 3 each at four CPUs; falsification tests shown failing in the broken form; B-28 cited, not built), re-check is relay 1031. O holds the codec build until relay 1028 returns.

- Seat P, 20:53 UTC: **PR #261** `claude/shard-timings-refresh` `9bf65511a` (full-alone; PR run 51664577680): `scripts/refresh-shard-timings.py` and the table rebuilt from ten green runs, 601 of 601 scenarios measured (was 558); 515 scenarios move shard. Review is relay 1032; lands after it and the PR run. Standing gap (PM to decide later): apply the 90% threshold on main only. First retry-visibility output: 5 pass-retried rows in ten runs (`wait_any_core` twice, `user_copy_fault`, `accel_migration_reservation`, `accel_model_residency`).

- Seat L, 21:27 UTC: 1021 answered at `claude/irq-window-primitive` `dd1d103a5` (7 commits from `af7849455`, the rebased round 3): R3.1 fixed in `kernel/src/log/stage_route.rs` with a host test that fails on the old expression; the comparator fixed, not narrowed (10 fixtures). 59 of 60 local scenarios at four CPUs; the one failure, `lapic_timer_tick_x2apic`, is put down to local QEMU 8.2.2 and the PM has asked for the same run on main. Its pitfall entry must be renumbered CP-118 to CP-127; the round-4 relay is queued when the renumbered head arrives.

- Seat L, 21:37 UTC: renumbered to CP-127; head `6dd25c38c`, round-4 range `af7849455..6dd25c38c`, relay 1033. `lapic_timer_tick_x2apic` fails 4 of 4 on plain main in the seat's container too (`apic_mode_not_x2apic`; local QEMU 8.2.2 boots in xAPIC mode), so it is not a finding against the branch.

### Re-checks returned, 2026-12-24 22:00 UTC (RETURN files banked in `Plans/`)

| Relay | Work | Result | Next |
|---|---|---|---|
| 1027 | byte tests (`claude/neom-adr-oracle-test-2` `9e29531f6`) | all closed | Seat O opens the PR |
| 1028 | codec-identity note `adb737f14` | clear to build at the narrower scope | Seat O builds it |
| 1029 | print-sites `c114d8d34` | OPEN on 9c: an event outside the reported range is not compared | Seat J fixes the host oracle |
| 1030 | 2b.3 depth checker `5beaa88e9` | F1, F2 and the scenarios closed; OPEN: F3 (AND/ADD/LEA on the stack pointer), the 832-byte cap in `fpu.rs`, machine-check depth, non-nesting is a premise | Seat Q; also bears on J.c.'s interrupt-stack decision |
| 1031 | HDA re-arm `30361ad4e` | OPEN: (d) a schedule where the base delivers one FIFO error and the fix none; model coverage wording; one stale row | Seat O |
| 1032 | PR #261 `9bf65511a` | passes except: logs not readable by the reviewer (PM verifies), `--logs` writes a cache (wording) | PM verifies, then lands |
| 1033 | primitive round 4 `6dd25c38c` | R3.1 closed; OPEN on the comparator only (R4.1 trailing-immediate target, R4.2 exit code) | Seat L |

### Second round of answers, 2026-12-24 23:15 UTC

- **Landed: #261** (shard timing table and its refresh script), landing run 51674832072. The PM re-derived the table from the 80 shard logs of the ten runs with the script's `--check`: no change (closes relay 1032's item 3).
- Seat J: `claude/print-sites-build` `a59a19aff`, relay 1034. Rebases onto #261 for its close-gate.
- Seat Q: checker `0b36ad7f0`, relay 1035. Reported against itself: the F2 pointer scan read zero bytes (now reads relocations); bounded installed entries are 3 of 6 (dev) and 4 of 9 (product). **PR #262** `claude/xsave-area-cap` `ec1e9d765` (PM decision: build the cap; FXSAVE fallback, never clamp, kill switch `xsave-area-uncapped`), relay 1038; full-alone. A separate interrupt stack would not carry the machine check: it needs its own IST slot (passed to J.c. with the open decision).
- Seat O: `claude/ot126-hda-rearm-race` `f4f4ec48a`, relay 1036: the fix now moves only the INTCTL enable and clears the shadow where the base did (status delivery equal to the base schedule for schedule; the PM's "clear only the bits read" was shown worse in 2,313 schedules). Opening the byte-tests PR, then the codec build.
- Seat L: `claude/irq-window-primitive` `787c1e6a8`, relay 1037: the off-mode claim now rests on a whole-image comparison (`image-compare.py`); the per-symbol script is a diagnostic.
- **Open with J.c.:** the unbounded interrupt entries (PM recommends a per-CPU interrupt stack plus a machine-check IST stack as one work item, residual stated meanwhile).

- Seat O, 23:17 UTC: **PR #263** byte tests (`claude/neom-adr-oracle-test-2` `e59bab9c0`, code tree equal to the cleared `9e29531f6`; relays 1025 and 1027), landing run fired. Codec-identity build `claude/ot126-codec-identity-deterministic` `2171bb971` (range `adb737f14..2171bb971`; 3 of 3 on the check and on its control at four CPUs), relay 1039.

### Third round, 2026-12-25 00:30 UTC (RETURN files banked)

- **Landed: #263** (ADR-028 byte tests), run 51685031773.
- 1034 (J): one input left; J fixes, opens the PR, PM verifies the line. 1037 (L): two small items; L fixes, opens the PR, PM verifies. **PM rule applied: a lane whose remaining finding is a one-line host-tool fix is verified by the PM against the reviewer's input, not sent round again.**
- 1038 (#262, Q): FAIL, real defect (OSXSAVE differs between the boot CPU and the others on the refused path); Q fixes; the PR run is void for the new head; needs a re-check.
- 1035 (Q): `leave` not checked; the machine check to be reported NOT BOUNDED on both kernels (no chasing the panic handler).
- 1039 (O): fixed at `ded8a47f7`, PM verifies. 1036 (O): two gates was the wrong shape; **single-gate plan approved** (`Plans/PLAN-2026-12-25-ot126-hda-rearm-single-gate.md` on `claude/ot126-hda-rearm-race` `d76c8fec1`): the base's service pass unchanged, only the INTCTL write deferred until the mask count reaches the entry count the re-arm consumed. Conditions: every counted entry that never counts a mask is enumerated; no enable after stop or quarantine; the matched model at three or more interrupts first.

- 00:30 UTC: **PR #264** print-sites (`claude/print-sites-build` `732ebf951`; the PM verified the post-1034 change, 19 lines in the host checker). Its first landing run 51694179271 was refused by the plan job: the PR's own run (51693612286) was not yet green. PM error (fired too early); re-fire when it is green. **PR #265** the interrupt-window primitive (`claude/irq-window-primitive` `1ad012c87`; R5.1 and R5.2 closed in a tool-and-report commit) conflicts with #264 in `kernel/src/log/block_sink.rs`: lands after #264, with Seat L's merge resolution given one narrow cross-family look first.
- 00:52 UTC: #262 fixed at `9f18c3153` (boot CPU clears CR4.OSXSAVE on the refused path; per-CPU census asserted), relay 1040.

- 01:27 UTC: relay 1040 CLOSED, **#262 clear to land at `9f18c3153`**; lands with #264 as a stack (#262 first; they merge cleanly) once each PR's own run is green.
- Seat Q's checker at `9fda06e06` (`leave` read; a handler whose chain ends in a panic is NOT BOUNDED): no open review item; exits 1 with 4 (dev) and 6 (product) unbounded arrivals, the machine check on both. 2b.3 waits only on J.c.'s interrupt-stack decision.
- #265 (Seat L) head `769fde1d1`: two real reds fixed: the `.text` size ceiling raised 1,633,221 to 1,709,957 bytes (the counted locks add about 48 KB after two cold paths were moved out of line; **PM accepted the raise, told J.c.**), and `obj_quota` check 6 corrected with a new check 7 (test only; the kernel keeps one table slot charged after a refused pair by design). Three conflicts with #264 prepared (`block_sink.rs`, `apic.rs`, the pitfall doc), 20 of 20 on the merged tree. Narrow cross-family look after the merge: the resolution, `fee1d7396`, `15ccaacf8`, the ceiling.

- **Landed 2026-12-25: #262** (XSAVE area cap) `6e7aac8d8`, run 51702308753; **#264** (serial B0 and print sites), run 51705098430, stacked on #262. Four landings since the review box was fixed: #261, #263, #262, #264.
- Seat Q's 2b.3 branch `fc7845246`: the checker now takes the 832-byte figure from the kernel's `XSAVE_AREA_CAP`; still exits 1 (4 dev, 6 product). Waits on J.c.
- Seat O: single-gate re-arm fix built at `claude/ot126-hda-rearm-race` `42269a2ed` (range `d76c8fec1..42269a2ed`; matched model at three handlers: zero differences from the base; exactly three product functions differ). **Review held** until one unattributed kernel panic (1 of 19 runs of `audio_hda_bringup_capture_lose` on the head, log lost) is counted on head and base, 60 runs each. Codec PR **#266** is a draft on #231 (`5fe025fb4`). `audio_hda_capture_scrub_kill` fails on #231's head too: its own lane, diagnosis first.
- Next: Seat L merges main into #265 with the prepared resolution; then one narrow cross-family look (the resolution, `fee1d7396`, `15ccaacf8`, the size ceiling).

### J.c.'s decision, 2026-12-25: interrupt stack, guard pages as follow-on

**J.c.: "yes, go with the interrupt stack and guard pages as follow-on."** Context: the honest stack-depth checker cannot bound the timer, reschedule, AHCI, machine-check (and in product xHCI and I2C-HID) arrivals on a 32 KiB thread stack; and Seat L then observed a real overflow (`usb_hotplug` on #265's branch: 33,440 B used, the scheduler struct overwritten, one CPU spinning; main runs that path a few hundred bytes under the limit).

- **OT-134 (new): per-CPU interrupt stack plus a dedicated machine-check IST stack.** Design note first (Seat Q, after the canary PR), cross-family review of the note, then the build. Core SMP: pitfall-bank consult, kill switch (old behaviour bit for bit), cross-family lens before landing.
- **OT-135 (new, after OT-134): guard pages under kernel thread stacks** (they are heap Vecs today; needs the allocation changed). Design note first.
- **Meanwhile:** 2b.3 (OT-129) lands with the residual stated in its design note and the checker's failing list recorded, not hidden: the checker runs as a report until OT-134 makes it pass, then becomes a gate. Seat L's `hid_keyboard` frame fix lands before #265. Seat Q's stack canary PR is the cheap detection backstop. B-30 records the missing guard.

- 03:36 UTC, Seat O: the panic is the base's: `audio_hda_bringup_capture_lose`, 60 alternated runs each: head 60 pass; base 59 pass, one panic at `capture.rs:600` (`stage_period`: the queue staged a period the ring had no room for). **B-31** (Seat O writes the row). The single-gate range `d76c8fec1..42269a2ed` is relay 1041. Codec PR #266 is ready again (`5fe025fb4`); the PM verified the post-1039 change (`2171bb971..ded8a47f7`: the post-check wait now needs one pass, four lines in the harness). `audio_hda_capture_scrub_kill`: hypothesis (an overrun takes the injected stop failure and quarantines before the kill, so the dead slot is never torn down); falsification test named; no fix before the PM decides.
- Backlog numbers: B-30 Seat L (kernel thread stacks have no guard page), B-31 Seat O (capture staging assertion). Next free B-32.

- 03:57 UTC: **PR #267** (Seat L) `claude/hid-keyboard-inner-on-heap` `527f3b732`, quick tier: `Inner.report_table` boxed; `bind_inner`'s frame 14,312 to 6,200 B; the hot-plug chain's deepest measured point on main is 29,768 of 32,768 B (3,000 B left), on the branch 21,656 B. Relay 1042. Lands before #265. #265's merge with main is done locally (`13df25b5b`, 24 of 24 scenarios) and held until then.
- Seat O: `scrub_kill` is the test seam (the injected stop failure is consumed by an overrun in all 7 failing runs, by teardown in all 3 passing); option A (test-only) is being built. **B-32**: a dead capture slot on a quarantined or stopped controller stays allocated until reboot (no recovery from quarantine; staging scrubbed); fix later with its own review. B-31 written at `5f1ee1229` on `claude/ot126-r3-land`. Next free backlog row B-33.

- 04:06 UTC: **PR #268** (Seat Q) `claude/kthread-stack-canary` `88d94aaa3`, full-alone: a 64-byte canary at each kernel thread stack's floor, checked at the five context-switch sites and first in the timer handler; the panic runs on the CPU's timer interrupt stack; kill switch `kthread-stack-unchecked`; timer path +29 instructions. Relay 1043. Guard pages need each stack as its own mapping (OT-135).
- **Seat L's survey of main, 32 KiB kthread stacks:** keyboard replug through a hub 29,768 B (measured), first plug 27,768 B (measured); **a hot-plugged USB-Ethernet (CDC-ECM) adapter is computed to overflow on main today**: `cdc_ecm::bind_inner` has a 23,048 B frame under the same chain (about 34,300 to 36,300 B), not measured, and no scenario hot-plugs one (the gate's adapter is present at boot). Seat L takes it: the same fix as #267 for `cdc_ecm`, a hot-plug scenario, and the boot path's stack measured. **B-33.**

- 04:13 UTC, Seat Q: the stack-depth check is a report (`claude/ot129-pq-2b-3a` `71106d68d`): exit 0 = every bound made holds and each unbounded arrival is on the recorded list; 1 = a bound fails or input wrong; 2 = an unrecorded gap (`--strict`: any). `--strict` passing with the list empty is OT-134's close condition. Relay 1044 (re-check of `0b36ad7f0..71106d68d`). Then: merge main, the PR (full-alone; its own run covers the scenarios), the design note rides in the PR. #267's own run 51720550256 is green.

- 04:23 UTC, Seat Q: **OT-134 design note** pushed, no code: `claude/ot134-interrupt-stack-design` `a01992cb8`, `Plans/NOTE-2026-12-25-ot134-interrupt-stack.md`. Relay 1045 (design review; Q holds on OT-134 until it returns). Side findings the note states, each to be ruled real or not by the reviewer, then given its own row: the timer stub's scratch slot is a global (safe only while one CPU ticks); the machine check and the NMI can run with a stack or GS chosen by ring 3 in the SYSCALL window; the four IST stacks are adjacent with no guard.
- PR #268's first run failed only the size budget (`.text` 1,638,005 against 1,633,221; the canary adds 6,512 B and main had 1,728 B of margin left). Q raised the ceiling to measured + 32 KiB at `696f6b47f` (budget file only; PM checked the diff). **Accepted.** #265 raises the same ceiling: whichever lands second re-measures on the merged tree and sets measured + 32 KiB.

### Reviews returned, 2026-12-25 04:42 UTC (all five within the hour)

| Relay | Subject | Result |
|---|---|---|
| 1041 jarvis | OT-126 single-gate re-arm | **Open, narrowly**: counter sentinel and wrap boundaries; the per-entry ordering statement is false as worded; one model metric; wording. Decisions, stop paths, product text close. |
| 1042 atlas | PR #267 HID keyboard frame | **Clear to land.** The HID mouse has the same table: follow-up. |
| 1043 janus | PR #268 stack canary | **Fail, one finding**: the failure record is built on, and read from, the damaged stack. |
| 1044 chad | 2b.3 checker report mode | **Not clear**: three ways the report mode returns 0 where 1 is right (F1 to F3). |
| 1045 janus | OT-134 design note | **Changes needed first**: handler bodies can reach yielding block I/O through logging; a nested preemption action must not be dropped. |

- Seat Q, SYSCALL-window note (`28f293595` on the design branch): **not** something ring 3 can trigger (needs a machine check inside three instructions of `syscall_entry`); closed by OT-134's machine-check IST slot plus a GS write first in the non-returning handlers. Open by measurement: CR4.MCE and CR4.FSGSBASE as found; whether ring 3 can get a non-canonical address to the exit `iretq`. B-34 (timer stub's global scratch), B-35 (IST stacks adjacent, no guard): rows to add from the note's section 8.
- Seat O: `scrub_kill` option A built on `claude/ot126-r3-land` `65032969a` (9/20 to 20/20; new `audio_hda_capture_scrub_overrun`); merge-up held until #231's rebase. `audio_hda_capture` `code=24` about 1 in 8, predates the change: being measured on #231's head.
- **#267 LANDED** `0f85e9153` (run 51726469255; batch-land-check exit 0, deletions 0, scan clean), 05:58 UTC.

### 2026-12-25 06:00 UTC

- **Product image is not exposed to the USB bind overflows** (Seat L, computed from the optimised kernel's frames, not measured: deepest hot-plug chain about 10 KB of 32 KiB; binds 5.8, 3.1, 3.0 KB). Test kernels are opt-level 0 and 3 to 4 times larger per frame; that is where the overflows are.
- **PR #269** (Seat L) CDC-ECM and HID mouse tables boxed; `usb_net_hotplug` fails on main (page fault), passes on the branch; full-alone. Relay 1047. Seat Q's canary did **not** catch that overflow (a 23 KB frame steps over the 64-byte canary): the case for OT-135.
- **PR #268** canary: relay 1043's F1 fixed at `920f67128` (diagnostic in registers; new `kthread_stack_overflow_exhausted`). Relay 1046.
- **2b.3 checker**: relay 1044's F1 to F3 fixed; the fix exposed that the product's shutdown stop IPI had been counted as a fault; PM chose to bound it (a narrow halt-loop rule), not record it: `61dfd7b51`. Relay 1048.
- **OT-134 note** amended at `7c91b99aa` (section 17). Relay 1049. Its prerequisite P0 (interrupt context is a stage-only section of the log) is Seat J's B-37 / CP-129 work, sent 05:10: a print in a handler body can reach the log sink's flush, a block write, inside the handler (a context switch in interrupt context with a virtio-blk sink); read from code, not yet reproduced.
- **PR #270** (Seat Q) `claude/user-top-page-guard`: the loader accepted a segment ending at 2^47, so a `syscall` in its last two bytes returns to a non-canonical address; emulator survives, real hardware believed to fault in ring 0 (not demonstrated; needs an installed program image, not web content). Fix: loader limit `0x7fff_ffff_f000` plus a two-instruction test on every return to ring 3. Full-alone. Relay 1051 (includes fetching the vendor manuals' IRET statements). J.c. told. B-36: the kernel owns CR4.MCE and CR4.FSGSBASE (after OT-134's note).
- **OT-126 re-arm**: relay 1041's four items fixed, `42269a2ed..1193d0ab1`. Relay 1050.
- **Largest frames on main** (Seat Q, `Plans/NOTE-2026-12-25-largest-frames-main.md` on the design branch; report code `claude/stack-depth-largest-frames`): target cap 4,096 B product, 8,192 B dev, report only until fixed. Product's largest frame is the write guard's arming initialiser, 10,552 B: size noted, nothing touched (guard changes are J.c.'s).
- Backlog rows to add to `docs/BACKLOG.md` on main: B-34, B-35, B-36 (text in Seat Q's notes), B-37 (Seat J).

- 06:15 UTC: **PR #265** pushed at `32f31a199` (merges of main incl. #267; hot-plug chain 24,984 of 32,768 B on the merged tree, 7,784 B left; the primitive adds about 3.3 KB to that chain in test kernels). Relay 1052. Seat J confirmed B-37 by scenario (`irq_sink_flush`: flush and a switch in interrupt context; no product image installs a block sink) and found B-38 (a sink flush re-entering its own device gate: self-deadlock, 5 of 5); building both, CP-129 and CP-130; next free CP-131, B-39.

### Reviews returned, 2026-12-25 06:26 UTC

| Relay | Subject | Result |
|---|---|---|
| 1046 | PR #268 canary re-check | **Clear to land.** Green on its head (run 51729024169). Landing run dispatched after this push. |
| 1051 | PR #270 user top page | **Clear to land.** Intel and AMD manuals both give a ring-0 #GP(0) for a non-canonical IRET target: the hardware halt is as believed (still no hardware run). Waits on its own run. |
| 1052 | PR #265 round 6 | PR body's ceiling figure is stale: body edit only, then clear. |
| 1050 | OT-126 re-arm re-check | Product closed; comments and note wording only. |
| 1047 | PR #269 CDC-ECM and mouse | Not clear: allocation failure at bind to be handled or documented; B-33's product figures to be labelled computed. |
| 1048 | 2b.3 checker re-check | Not clear: the halt rule accepts a conditional backward branch. |
| 1049 | OT-134 note re-review | Changes needed: P0 cannot assert at the switches before R1/R2 convert the timer and IPI bodies; fatal chain ordering; guard-fault reporting space. |

### 2026-12-25 07:40 UTC

- **PR #268 (kernel thread stack canary) LANDED** as `883f8424d` (run 51739515507, batch-land-check exit 0, deletions 0, scan clean). Six landed this session.
- **#270** green on its head `c88943cd6` (run 51733767899) and review clear, but it now conflicts with main after #268 (`kernel/Cargo.toml`, `kernel/src/test_harness.rs`: adjacent additions). Seat Q merges main; then its own run again, then landing.
- **#265**: PR body fixed (relay 1052's one item). Own run on `32f31a199` red on `v1_console_liveness` 4/4: a test-output race (neo-shell wrote its exit line in three writes; a kernel line from another CPU landed inside). Fix `d80fafad8` (one write) goes in with the merge of main as one push. B-39 records two more split lines.
- **#269**: relay 1047's two items answered in `4ecc042a9..ecd1fb060` (tables allocated before endpoint activation, a pure move, PM-verified; figures labelled). Own run in flight.
- **OT-126 re-arm fix**: relay 1050's comment items fixed `1193d0ab1..0e30be27f`, PM-verified comments and note only; product text byte-identical (seat's measure). Clear for its PR after the merge-up.
- **Audio stack merge-up** (Seat O): approved plan: merge main into each branch (no rebase), one pass after #268: #221, #222, #223, #224, #231, re-arm, #266. One real conflict (xtask retry loop). B-31 tests: closure search on #223 `e7eaebac2`; real-control replay local, first commit on #231 after its merge. One relay for the resolutions when the table arrives.
- **B-37/B-38** (Seat J, `claude/irq-entry-stage-only`): depth count carried across the switch wrappers (Seat Q's trap), no switch assertion (relay 1049); B-38 by gate-holder record; PM ruling: widen to any block gate held (two-device lock-order panic), or the seat says why not. PR after merging main; core-SMP review.
- Relays 1053 (checker halt rule) and 1054 (OT-134 note, third read) queued. Backlog rows B-34 to B-39 added.

- **08:05 UTC, relay 1053 returned, NOT CLEAR:** halt rule closed; F1 and F2 open, one root: the checker never asks whether control can fall off a function's end past a final never-returning call. Seat Q fixes the root (any branch landing past the last real instruction, or a last instruction that is not a return, unconditional jump or call to a proven never-returning function, makes the function fall-through-possible: refuse). Seat Q also merged main into the 2b.3 branch (`a9dd7c263`): thread stack capacity now 32,704 B; the canary's own failure path (a run-time stack move) given a named, shape-checked account: a loosening of one refusal for one function, to be reviewed; a scenario's stack fill moved above the canary. One relay for all of it once the fix is in. This lane's checker has now bounced four rounds.

- **08:25 UTC:** #269 green on `ecd1fb060` (run 51741670679, no retries); conflicts with main in `docs/BACKLOG.md` only; Seat L pushes the docs merge and its landing run starts at once. #265 pushed once, head `572cc0b86` (shell single write, merge with #268: canary then publish at five switch sites, ceiling 1,727,029); relay 1055 checks the merge. #265's last run had two guest-fail retries (`tick_preempt_ring3`, `frame_audit_dirty_exit`); Seat L is measuring 20 runs each on #265 and on main; #265 does not land if it fails more than main. #270 merged main (`3d82abcfe`, keep-both, PM-verified), run in flight. Audio stack: seven merges pushed; `audio_hda_codec_identity` on #266 raced after the merge (reads evidence before the service's first pass): test-only wait approved. 2b.3 branch merged main (`a9dd7c263`).

### 2026-12-25 08:55 UTC

- **PM error: #269's landing run 51754939621 was refused at the plan step**: "PR #269 (full-alone) is not green on its head 80d332517". I had started it without waiting for the PR's own run on the docs-merge head, reasoning that the trees were the same; the landing chain requires eight passing shards on the exact head, and it is right to. No harm (the run stopped in the plan job; nothing landed). #269's own run on `80d332517` is in flight; land when green. **Rule kept: own head green first, always.**
- Relay 1055 PASS: #265's merge with the canary clear at `572cc0b86`; head `9c6a09179` adds comment lines only (PM-verified). #265 waits on its own run and on the flake-rate comparison (`tick_preempt_ring3`: 2/20 on #265, 1/20 on main, same reason line, a 60 ms gap against a 40 ms limit; 50 more each running; `frame_audit_dirty_exit` 0/40).
- Relay 1054: OT-134 note READY TO BUILD P0a and F0; P0b's report gate, R0's page-fault entry contract and the STI gate wording to be corrected before their rungs.
- PR #271 (Seat J, B-37 and B-38, wide rule, head `b1c5a0698`, full-alone): relay 1057. Checker root fix (Seat Q, `cf53af7ac`): relay 1056.
- #270 on `3d82abcfe`: run in flight.
- Landing order as runs go green: #270, #269, #265, #271 (each trial-merged; #265 and #271 meet at the switch sites: the second merges main).

### 2026-12-25 09:35 UTC

- Relay 1057 (#271) NOT CLEAR: F1 unchecked GS read in the gate query on NMI and panic paths from ring 3; F2 the incoming thread's id is published before the canary check, so a gate holder's canary panic drains into its own gate. Count and carry pass. To Seat J.
- Relay 1056 (checker) NOT CLEAR, fifth round: the property is sound for modelled control flow; LOOP-family transfers are unmodelled (must be refused); the canary account checks CLI adjacency by text, not by path. To Seat Q.
- Audio stack merged up (Seat O): heads #221 `fe5a37b1e`, #222 `76a5f1ec1`, #223 `c064238ab`, #224 `def675746`, #231 `b26649991`, #266 `b5e631453`, re-arm now **PR #272** `e0eeae2ca` (on #266). All full-alone; land in that order, one at a time, each green on its own head first. Regression set 52/52 on the top. Relay 1058 reviews the resolutions. #232 (one xtask conflict) and #246 (clean) measured, not moved.
- Runs in flight on own heads: #270 `3d82abcfe`, #269 `80d332517`, #265 `9c6a09179`, #271 `b1c5a0698`.

- **09:55 UTC:** OT-134 rung F0 is **PR #273** (Seat Q, `claude/ot134-f0-fatal-report` `b80539a9f`, full-alone): relay 1059. The seat states there is no static stack bound for the fatal report (measured about 3 KB; `core::fmt` not closed); the relay asks whether that is enough. OT-134 note third amendment `236304c76` (section 19); re-read when P0b is next. Largest-frames branch rebased, head `5b9ad73ad`.

### 2026-12-25 11:20 UTC

- **PR #269 (CDC-ECM and HID mouse binds off the stack) LANDED** as `3618261bd` (run 51767253105, batch-land-check exit 0, deletions 0, scan clean). Seven landed this session.
- **#270** green on `3d82abcfe` (run 51751893135), trial merge clean: landing run dispatched after this push. **Main frozen until it ends.**
- **#265** green on `9c6a09179` (run 51754784429, no retries), relay 1055 clear, trial merge clean: lands after #270. `tick_preempt_ring3` fails on main too (3 in 52 so far against 2 in 20 on #265; totals pending): a flaky test on main, to get a backlog row.
- **#271** relay 1057's F1 and F2 fixed, `b1c5a0698..9abd14ebf`: relay 1061. (Corrected: it does NOT conflict with main; the first check ran without fetching the branch.)
- **#273** (F0) green on `b80539a9f`; relay 1059 out. (Corrected: no conflict with main.)
- Checker: mnemonic table, `cf53af7ac..6423ca4e0`: relay 1060.

### 2026-12-25 12:40 UTC

- **PR #270 (user top page guard) LANDED** as `44f6f15f5` (run 51777395598, batch-land-check exit 0, deletions 0, scan clean). Eight landed this session.
- Four reviews returned and banked: **1058 audio merge-up CLEAR** (one claim to correct on #223); **1059 (#273 F0) not clear**; **1060 (checker) not clear**, round six; **1061 (#271) not clear**, two narrower items. Findings sent to Seats O, Q, J.
- **#265**: green, review clear, trial merge onto `44f6f15f5` clean. Held only for Seat L's flake totals on `tick_preempt_ring3`.
- **Audio stack**: resolutions clear; each PR needs a green run on its own head, then lands in order #221, #222, #223, #224, #231, #266, #272.

### 2026-12-25 14:05 UTC

- **PR #221 (audio, first of the stack) LANDED** as `ed60bf1e2` (run 51786788756, batch-land-check exit 0, deletions 0, scan clean). Nine landed this session. Seat O now merges main into #222 and up the stack.
- **#265**: Seat L's totals: #265 2 fails in 30, main 3 in 52, identical failure. Not worse than main: lands now (landing run dispatched after this push; **main frozen**). Backlog row B-40 for the test's margin.
- **#271**: relay 1061's two items fixed in `9abd14ebf..3ee00003c`: relay 1063. Merges main after #265 lands.
- **Checker**: relay 1060's four fixed, `6423ca4e0..4ee8f88ea`: relay 1062. PM ruling: the three shapes stay checked; jump-table recognition and text-read stack effects are printed assumptions.
- **#273** becomes **F0a** (PM ruling): no block I/O and no lock wait in the report's own calls; clears no dependent rung. **F0b** = the closed reporter (no `core::fmt`, checker-bounded, second-fatal record), before P0b; not started. Note section 20 on `claude/ot134-interrupt-stack-design` `5d427481d`. #273 head `927b791d0` (main merged), CI running; re-check `b80539a9f..0b27e07c3` queued when green.
- Seat O corrected B-31's coverage wording on #223 (`004e4ed2b`).

### 2026-12-25 15:25 UTC

- **PR #265 (irq-window primitive) LANDED** as `b81c484ec` (run 51796138419, batch-land-check exit 0, deletions 0, scan clean). Ten landed this session. Main is NOT frozen: no landing run in flight.
- **#271**: relay 1063: production closed. Two test-build paths print before the terminal record. Seat J moves the record ahead of both, merges main (#265), runs CI; PM checks the diff and lands on green. No further relay.
- **Checker**: relay 1062 not clear, round seven, three synthetic inputs (table reader stops early; comment grammar; shape held before a later revocation). Seat Q fixes. PM position: one more round; if round eight finds only synthetic inputs again, the checker opens as a report-only PR with its limits printed.
- **#273 (F0a)**: CI went red on `927b791d0` (shard 6, `panic_serial_wedged_other`, the seat's own change); fixed in `373f762e1`; CI running. Needs main merged after #265 if it conflicts. Re-check `b80539a9f..<green head>` is relay 1064 when green.
- **#222**: head `a051a4c84` predates #265; Seat O merges main again; lands when green.

- 15:35 UTC: checker's three fixed, `4ee8f88ea..b14ef8315`: relay 1064 (last round before the PR; any remaining hand-built-input finding becomes a printed limit and a backlog row). PR #274 (CP-128, docs) merged as `63d5ba87e`. #273's re-check is relay 1065 when its merged head is green.

### PL scope, 2026-12-25 (in force until he changes it)

- **Keep going on the interrupt stack (OT-134) only.** That covers #271, #273 (F0a), F0b, the later rungs, and the stack-depth checker they depend on (Seats J and Q).
- **Seat O finishes the audio stack** (#222, #223, #224, #231, #266, #272), **then stops.** No new work for Seat O after that without his word.
- Seat L stays idle. No other seat is woken. No other lane is started (B-36, B-39, the older audit backlog, OT-135 all wait).

### 2026-12-25 18:30 UTC

- **PR #222 (audio, second of the stack) LANDED** (run 51817399006). Eleven code PRs landed this session. Seat O merges main into #223 next.
- **Checker**: relay 1064 CLEAR as a report-only tool. It is **PR #275** (`claude/stack-depth-checker`, `7078eac7e`), checker only, onto main, nothing from the parked PQ install stack; tier full-alone (xtask is gate machinery). About 400 lines unreviewed (conditional reporting, `--chain`, an `xchg` fix, the recorded list): relay 1067. Running it on main found that PR #270 left four interrupt entries without a bound: recorded with a printed reason, B-42, OT-134 note section 21 (`10dce2249`).
- **#273 (F0a)** green on `3b81f3f8e`: relay 1065.
- **#271** green on `5dc1e2e7f` after merging #265; the seat dropped its own checked bit reader as redundant with #265's route, so it gets a cross-family check, not a PM-only one: relay 1066.
- Backlog rows B-41, B-42.

### 2026-12-25 19:15 UTC

- Three reviews back, all clear: **1065 (#273 F0a) clear to land**; **1067 (#275 checker) clear to land**; **1066 (#271)** no production blocker, one CP-130 wording item, fixed in docs after landing.
- Trial merges onto `67aef29bf`: #271, #273, #275, #223 each clean. Pairwise: only **#271 and #273 conflict** (4 files). Landing order: **#271** (run dispatched after this push; main frozen), then **#275**, then **#223** when its run `51828725197` is green, then **#273** after Seat Q merges main and its run is green.
- Do not edit `docs/BACKLOG.md` on main until #223 lands (it carries rows there).
- After #273: F0b (the closed reporter) is the next OT-134 rung; not started, needs a design section review first.

### 2026-12-25 20:15 UTC

- **PR #271 (OT-134 P0a: interrupt and fatal paths stage only) LANDED** (run 51833675963). Twelve code PRs landed this session. Seat J follows with a docs-only CP-130 wording PR, then waits.
- **#275** (checker) landing run dispatched after this push; main frozen. Then **#223** (green on `01016d689`). Then **#273** after Seat Q merges main (conflicts with #271).
- **F0b design**: note section 22, `10dce2249..8b9055ca2`: relay 1068. No F0b code until it returns READY.

Next relay number: **1076**. Next backlog row: **B-43**. Next backlog row: **B-40**.

## 2026-12-25 21:45 UTC

- **PR #275 (stack-depth checker) LANDED** as `7eb028bb3` (run 51842518624, check exit 0, deletions 0, scan clean).
- **PR #276 (CP-130 wording, docs only) merged** by the PM. Seat J is done until the next OT-134 rung.
- **PR #273 (F0a)**: Seat Q merged main (#271) at `b4d081180`. Not a plain merge: two of #271's scenarios failed on the
  merged tree, and the fix changes behaviour. The terminal NMI no longer sets the machine-wide fatal flag (that CPU rests
  on #271's per-CPU stage-only mark; its line takes the ordinary log route); the canary stop gives #271's drain-skipped
  witness on the early return (test builds only). This departs from what relay 1065 cleared, so **relay 1069** is a full
  review of `3b81f3f8e..b4d081180`, not a narrow check. #273 does not land before it returns clear and CI is green.
  If it clears, the note's F0a list gets "machine-fatal entries" for the flag.
- **PR #223 (audio)**: landing run dispatched after this push; then Seat O merges main into #224.
- Scope unchanged: interrupt stack (Seats J, Q) and Seat O finishing audio, nothing else.

## 2026-12-25 23:15 UTC

- **PR #223 (audio) LANDED** as `04d762bb2` (run 51852263069, check exit 0, deletions 0, scan clean). Seat O told to
  merge main into #224. Remaining audio: #224, #231, #266, #272; then Seat O stops.
- **Relay 1069 (F0a after merge with #271) RETURNED: FAIL items 1, 3, 4.** PM rulings sent to Seat Q:
  1. Real, fix it: every explicit flush (`flush`, `flush_locked`) skips on a terminal-marked CPU, with a scenario that
     has a sink installed and takes the NMI test tail, and a control.
  2. Item 3 is inherited, not new in this PR: record it as a stated limit in the PR and CP-125; F0b's shared claim owns it.
  3. Item 4: do NOT move the mark above the shutdown park (parking every CPU would overflow the terminal table and stage
     the shutting-down CPU's own log). Correct the PR wording instead: the NMI marks before any print.
  Also open: `pipe_stdio` failed 4 of 4 on shard 5 at `b4d081180`; Seat Q's one-write fix `9500cb6a4` rests on an
  unproven explanation. The re-check asks whether the merged tree changed when kernel log lines reach the UART.
  Next review of #273 is its fourth round: GPT-6-Astra per the routing table.
- **Relay 1068 (F0b design) RETURNED: NOT READY.** Seven things to change in note section 22 (see the queue line). The
  four open questions are ruled yes, as the reviewer recommends. Seat Q revises section 22 after the F0a fix; then a
  re-review; no F0b code before that.

## 2026-12-26 00:15 UTC

- **PR #273 (F0a)**: Seat Q pushed the relay-1069 fixes, head `78ff94666` (CI running). Explicit flushes now skip on a
  terminal-marked CPU; two new scenarios and one control; the two inherited limits stated; NMI order unchanged with the
  wording corrected. `pipe_stdio`: Q shows from source that this PR does not change the UART path on that scenario, so
  the race, if that is what it is, is already on main; still unproven (shard 5 was green on `9500cb6a4`). **Relay 1071**
  (narrow re-check, fourth round) queued. Lands only when it clears and CI is green on the exact head.
- **F0b design**: section 22 rewritten at `1bc6e87c7`; **relay 1070** (re-check) queued. No F0b code.
- Seat Q note: CP-125's Source line cites a Linux 8250 try-lock path that newer Linux has replaced; principle stands,
  citation is of an older Linux. Fix the citation in the next docs pass.
- **PR #224 (audio)**: Seat O merged main, head `ac550c389`, CI run 51863329895.

## 2026-12-26 02:00 UTC

- **PR #224 (audio) LANDED** (run 51871986992). Seat O told to merge main into #231. Remaining audio: #231, #266, #272.
- **Relay 1071 (F0a, #273)**: one item left (the `serial-timing` exit summary waits on SERIAL in the NMI test tail).
  PM call: if Seat Q's fix is confined to the test tail and the summary guard, the PM reads the diff and lands with no
  fifth relay; anything wider goes back for review. CI was green on `78ff94666` before this.
- **Relay 1070 (F0b design)**: two items left (early-boot slot lookup; group 9 control). PM call: the PM checks the two
  paper answers against the RETURN; if they hold, Seat Q starts F0b code once #273 has landed. The F0b PR gets a full
  cross-family review.

## 2026-12-26 04:15 UTC

- **PR #273 (OT-134 F0a) LANDED** as `15b784fa9` (run 51887948136, check exit 0, deletions 0, scan clean). The last fix
  (`e1014d894`, the `serial-timing` exit summary on a terminal CPU) was read by the PM and accepted without a fifth relay:
  test tail, scenario registration and doc lines only.
- **F0b design accepted** at note `8d567b4e5` (PM checked the two relay-1070 items: CPUID-only slot lookup with the shared
  early set; group 9's `geometry_read_while_publishing` witness). **Seat Q is cleared to build F0b** on a new branch from
  main. F0b is full-alone and gets a full cross-family review.
- OT-134 rungs: P0a (#271) landed, F0a (#273) landed; next F0b, then P0b, R0, R1, R2, R4, R5.
- **PR #231 (audio)**: green on `d41dce296`, trial merge onto main clean; landing run dispatched after this push.
  Remaining after it: #266, #272; then Seat O stops.
- Open docs item: CP-125's Source line cites an older Linux; fix in the next docs pass.

## 2026-12-26 05:40 UTC

- **PR #231 (audio) did NOT land.** Landing run 51896077539 failed in host tests only: `shard_weights_are_measured_seconds`,
  "only 601 of 670 suite scenarios are measured: refresh the table". #231 alone and main alone each pass; together
  (main gained F0a's scenarios) they cross the threshold. (An earlier push of this entry said it had landed; that was
  wrong, written before reading the lander's output.) Seat O told to merge main and refresh the shard weight table.
  Remaining audio: #231, #266, #272. Expect the same on the next PR that adds scenarios, F0b included.
- **F0b build, two design corrections ruled by the PM** (Seat Q stopped and asked both times):
  1. Kernel Rust at opt-level 0 keeps a panic arm on every atomic access and index, so the closed-chain gate could never
     pass, the #271/#265 marks included. Ruling: the reporter is its own `no_std` crate with a per-package profile
     override (one code generation in every kernel), and the marks' write side moves into it with the old functions as
     thin wrappers. Spike passed: chains closed in dev and product, identical instructions with `codegen-units = 1`,
     marks queryable, 18 existing scenarios still pass.
  2. The design had the terminal NMI claim the panic word, which would stop the whole machine. Ruling: the NMI uses the
     reporter in a non-claiming mode (emit, publish to its slot, halt); the durable copy is made by a surviving CPU from
     the READY slot, logged once, or becomes its own small rung after F0b if not contained. This changes what relays
     1065, 1069 and 1071 reviewed for the NMI and leads the F0b PR's review notes.
- F0b WIP is on `claude/ot134-f0b-fatal-reporter` (`3c3632f13`); note section 22 updated by the seat.

## 2026-12-26 08:35 UTC

- **PR #231 (audio) LANDED** as `4f5809dbe` (second landing run 51914385536, check exit 0, deletions 0, scan clean). It
  carries the shard timing refresh: 670 of 670 scenarios measured. Seat O told to merge main into #266. Remaining: #266, #272.
- **F0b**: built on `claude/ot134-f0b-fatal-reporter`; local regression clean (60 scenarios, 22 controls, 12 kill-switch
  runs; gate 18 entries, 0 failures). Seat Q told to merge main and open the PR. Points for the review, in the PR:
  the separate crate and the marks moved into it; the non-claiming NMI with the peer-made durable copy; six
  re-specified scenarios; kill switch NOT byte-identical (function bodies identical by `scripts/compare-kernel-functions.py`,
  two functions exchanged, one constant moved; 423 bytes of `.text` differ) -- flagged to the PL; a default-build
  scenario added so `terminal_cpu_never_flushes` keeps a live control.

## 2026-12-26 08:55 UTC

- **PR #277 (OT-134 F0b) open**, head `00e034b76`, 36 files, about 5,000 lines, full-alone. Two reviews queued in
  parallel: **relay 1072** (kernel and the new `kernel/fatal` crate) and **relay 1073** (the checker's bound mode,
  xtask, CI step, compare script). It lands only when both clear and CI is green on the exact head.

## 2026-12-26 11:10 UTC

- **PR #266 (audio) LANDED** as `c1d8bd4ad` (run 51931415692, check exit 0, deletions 0, scan clean). Seat O told to
  merge main into #272, the last audio PR; after it lands Seat O stops.
- **PR #277 (F0b)**: relays 1072 and 1073 both NOT CLEAR, five fixes sent to Seat Q with rulings: K1 logged only after
  the line is accepted, retry otherwise; K2 `sink_gate_nmi_stage` observes the real record, with a drop control; H1 a
  pointer call in an entry-prefix function fails the gate, a panic callee fails unless on a printed per-entry exclusion
  list; H2 re-entry composed per entry and per stack; H3 the compare script covers loaded data sections, claim stated
  as code-body and data-content equivalence. Head `d36c1c073` fixes two red jobs from the first run (dependency audit
  lint; the product XSAVE boot job's controls, a seventh re-specified check). Narrow re-checks follow the next push.
- User-visible once F0b lands: a fatal trap shows a band of `[ fatal ]` lines at the top of the screen, not the panic bar
  (Zenbook runbook note is in the PR).
- Cleanup owed: delete origin branch `claude/ot134-f0b-hold` after #277 lands.

## 2026-12-26 11:35 UTC

- **PR #277 (F0b)** head `1bb047ed2`: all five review fixes in one push, CI running. **Relays 1074** (kernel re-check)
  and **1075** (host re-check) queued on `00e034b76..1bb047ed2`.
  - The stricter gate found a real panic edge in the product kernel's double fault handler (overflow-checked additions
    ahead of the report); rewritten with wrapping arithmetic, host test holds old and new equal.
  - No real row exceeds its stack under per-stack re-entry: worst 7,488 of 20,480 B.
  - Kill switch claim, as now measured against main `88f0c0b39`: all 1,979 function bodies identical; data differs in
    two named classes only (one TypeId constant whose value depends on the feature set, with the pool neighbours it
    shifts; 109 panic-location line numbers in files the PR changes). Not byte identity. Flagged to the PL.
  - PM accepted: test-kernel hooks in a handler are excluded from the entry-prefix panic rule by the
    `kernel::test_harness::` prefix and listed; relay 1075 checks the prefix matches nothing in the product kernel.

## 2026-12-26 12:55 UTC

- **PR #277 (F0b)**: CI green on `1bb047ed2` (run 51940644114). **Relay 1074 CLEAR** (kernel). **Relay 1075**: two
  small host-only items left (non-empty exclusion reasons; the product gate must fail on a test-hook prefix match, which
  Seat Q already built at `1f2dfd6b4`, held). PM call: Seat Q pushes both plus the wording fix ("every address with a
  valid published region"); if the delta from `1bb047ed2` is `tools/xtask` and docs only, the PM reads it and lands when
  CI is green on the exact head, with no further relay.
- Kill switch, final statement: function bodies identical; two named data classes differ (a TypeId constant, panic
  line numbers). Both reviewers accept it as stated; neither calls it full equivalence. PL was told; no objection yet.
- **PR #272 (audio)**: Seat O's CI nearly complete on `d88f8bfd4`.

## 2026-12-26 15:25 UTC

- **LANDED #272 (audio, last of the stack)** as `cec2da247` (landing run 51950478647). Audio stack complete. Seat O told
  to stop; no new work for Seat O (PL instruction).
- **LANDED #277 (OT-134 F0b, fatal reporter)** as `80872fc52` (landing run 51959549200), head `76ff2b6ae`. Relay 1074
  clear; relay 1075's two host items closed by a `tools/xtask`-and-docs-only push the PM read (no further relay, #273
  precedent). Kill switch: function bodies identical, two named data classes differ; named exceptions, not full equivalence.
- OT-134 rungs done: P0a, F0a, F0b. **Next: P0b** (owns B-42), then R0, R1, R2, R4, R5. OT-135 after OT-134.
- Scope (PL): interrupt stack only (Seats J, Q). Seat L idle, Seat O stopped. Next relay number: **1076**.
- Owed docs: CP-125 Source line; stale comment above `on_stage_only_cpu` in `block_sink.rs` (next code PR there).

## 2026-12-26 17:30 UTC: STOPPED (PL, usage at 91%)

- **Everything is stopped. Wake no seat and start no CI run until the PL says so.**
- Seat J told to push and hold on `claude/ot134-p0b` (P0b partly built, no CI run yet, no PR review queued).
  Rulings already given: panic drain refuses in an interrupt (1a); B-42 static half moves to R5 (a).
- Seats L, Q idle; Seat O stopped (audio complete).
- Open PL question: resume the full interrupt stack (P0b, R0, R1, R2, R4, R5), or stop after P0b and do
  guard pages only (OT-135).
- Leftover branch `claude/ot134-f0b-hold` could not be deleted from here (proxy refused); harmless.

## 2026-12-31: parked for resume, Ladybird notes (OT-61, browser)

Still STOPPED; nothing here starts work. Updates the Ladybird section of `Plans/RESEARCH-2026-07-12-web-browser-FINDINGS.md`.
Source: news coverage through search summaries. ladybird.org was not reachable from the PM session, so **read the primary
pages (ladybird.org/download, its news posts, the repo) before relying on any of this**.

- First public alpha 2026-11-23: Linux and Apple Silicon macOS. Beta planned 2027, stable 2028.
  **Corrected 2026-12-31:** an earlier version said there is no native Windows build. Their PR #20776 (merged 2026-12-28)
  adds self-update to a Windows copy "installed with the installer", so Windows installer and ZIP copies exist in the code;
  whether one is offered for public download is not confirmed.
- Team's own words: "modest, but functional"; some sites fail or crash; "make no promises about security".
- Listed as development work: moving style and layout to Rust. Licence BSD-2-Clause (our July audit).
- Lessons: (1) supports staying on Servo rather than writing an engine; (2) copy their plain statement of what does not
  work for our first browser release; (3) their process split (per-tab content, network, image decoders) fits our
  capability model; (4) watch the Rust style/layout work for reusable parts, too early to plan on.
- On resume: compare our Servo process layout with their `Documentation/ProcessArchitecture.md`; check how far the Rust
  move has got. Reading only, no build.
- **Updater design worth comparing with our signed-install stack** (LadybirdBrowser/ladybird PR #20776, read from the PR
  page, not the diff): size and SHA-256 checked against a release list; installer signature and version checked before it
  runs; downloads only from one fixed host, sizes capped, no cookies sent, stalled downloads cancelled; the old copy stays
  open until the installer is past the permission prompt; copies it cannot update safely only get a link.
  Review-bot finding to test ours against: a release withdrawn after download could still be installed (thread marked
  resolved; fix not confirmed).
