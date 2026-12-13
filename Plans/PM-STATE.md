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

**Open PRs, in landing order:**
- **#184–#188 + #134** (Seat M; all cleared, relays 533/534/536/542/543/449 plus the scrim relays 676/677): Seat M is
  rebasing each and checking its head carries exactly the cleared content; then one shared batch run.
- **#197** (A1b, Seat J; cleared at `44fa10ba0`, relay 682): its batch on main went red only with #172 present
  (`desktop_windows_minimise_boot` hangs 4/4, run 47703428582; passes in 60 s on the pre-#172 branch). Seat J is
  diagnosing; head now `e7dc39ec7`. A code change beyond the rebase needs a narrow re-check.
- **#158** (Seat P, shared full batches; the landing-mode unlock): relay 659 FAIL item 3 (four-shard evidence has no
  pre-reshard date check). Sent to Seat P 12-07.
- **#193** (Seat P): review queued as relay 684. **#166**: Seat P dropping `tools/b9-property-pilot/` (relay 568's
  last item). **#173** (docs-only runbook): PM to read and land. **#115** (orphaned since 11-13): Seat Q adopting,
  branch-only rebase; it needs a cross-family review and a CP table.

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

**Relays:** next number is **915**. Out: 914 (Wi-Fi scan replay harness, host only, Atlas; `5fe3e5515`). Banked: 912 (serial print ring THINK r2 still open on eight items). **PM ruling, serial path:** split it. Phase A, small and first: the UART presence probe (stop writing an absent UART), separate timing of the UART half and the screen-mirror half of a print, and the audit's hot call sites moved to print after their lock drops. Phase B: the buffered ring, design continues at its own pace (next re-read on GPT-6-Astra). Lenovo Monday checklist is at `f28e48823` on `claude/lenovo-monday-checklist` (docs, lands after #234; sent to J.c.). Out: 913 (T0c-3c fix round, Atlas; `92d7a478b`). #218's red was the scenario `tick_preempt_ring3`, not the PR (Seat N: byte-identical kernels; the limit assumes three runnable on the boot CPU and four are); the failed shard is re-run, and Seat N fixes the scenario on its own branch ahead of other work. I3b-1 (the presence light follows the token rate) cleared at `51a97c0d1` (relays 890, 905 + PM check of the rate-meter fix against the reviewer's exact sequence); design at `7e8fb7722`. Its PR waits for I3b-0, #228 and the CI queue. Out: 912 (serial print ring THINK r2, Chad on Sol; `520986c4d`). Banked 09:20 UTC 12-13: 909 (rung 2b.2 FAIL: a trial release on a committed anchor can be replaced; Seat Q), 910 (long interrupts-off syscalls THINK FAIL, r2 with Seat L), 911 (audio deferred log FAIL, Seat O). Out: 911 (audio deferred log, Chad on Sol; `3dcfc3b15`). Out: 910 (long interrupts-off syscalls THINK, Janus on Sol; `5f0d61bf5`). Write-guard THINK is at `c668a2477` (survey plus the md-at-end rule); its r2 answering relay 900 is with Seat Q. Out: 909 (rung 2b.2 admission decision, host only, Jarvis; `5772b7f92`). #234 C1 and C2 cleared at `b1bd10bad` (relays 895, 899 + PM check of the ten-digit count cap); it lands when the run on that head is green. **K1 (#235) first boot FAILED:** its own scenario `net_socket_lineage` hangs on shard 3 in all four attempts, after the worker spawns and before any seam; Seat D is diagnosing (the off and one-CPU variants on the other shards will separate userland, kernel and SMP causes). Two source reviews had cleared K1; the boot is the proof, as stated. Seat L's revoke state model (`3d5f87b64`, section 1c) is read and accepted by the PM; build follows. Banked 09:00 UTC 12-13: 905 (I3b-1: one timing defect, Seat M), 907 (T0c-3c: three fails, Seat N), 908 (socket-close: three narrow items, Seat D). **CI results 08:45 UTC:** PR runs green for #211, #212, #213, #214, #216, #217, #219, #220, #221, #222, #223. RED: #215 (`product_integration` failed four attempts, neo-init exit 302; plausibly the PR's own, Seat D) and #218 (`tick_preempt_ring3` starved four attempts; Seat N to say whether it is the PR's). #221 now conflicts with main in `docs/concurrency-pitfalls.md` only (the PM added CP-117 to main). chain7 (after chain6): #211, #217, #216, #212, #214, #220, #213. Banked 08:45 UTC 12-13: 900 (write-guard THINK FAIL, r2 with Seat Q), 902 (serial print ring THINK FAIL, r2 with Seat J), 903 (codec-identity check: four fails, Seat O), 904 (socket-close: removal races closed; three items open, two answered by `340a19a0b`), 906 (Wi-Fi scan layer step 1 cleared at `6bc4d4ca3`). Out: 908 (socket-close narrow re-check, Jarvis). Relay 904 now points at `340a19a0b` (Seat D added the three design-read items). Out: 907 (T0c-3c, owner-facing side, never booted, Atlas; `e5cd44a0e`). Out: 906 (Wi-Fi scan layer, second fix round, Atlas; `6bc4d4ca3`). Seat Q starts rung 2b.2 (admission decision, host only) on `claude/ot129-pq-2b-1`; the write-guard THINK is at `8426e28e3` with a fetched survey. Out: 904 (socket-close build, fourth round, single-remover structure, Jarvis on Astra; `6b6d28b8a`), 905 (I3b-1 fix round, Chad; `1e36db079`). Banked 08:30 UTC 12-13: 898 (revoke: two mark-lifecycle sequences open, Seat L), 899 (#234: one test case, Seat K), 901 (#231 cleared at `00f57e2a6`). Out: 903 (deterministic codec-identity check, Atlas; `7908427fb`). Out: 901 (#231 control isolation, Janus; `00f57e2a6`), 902 (serial print ring THINK, Chad on Sol; `6e21204a4`). Speech S0 (#246) cleared at `7d107bffa` (relay 883 + PM check of the attribution NOTICE). The OptiPlex runbook notice is on main (`b35811ed2`). Out: 899 (#234 fix round, Chad; `6282bc65b`), 900 (write-guard THINK, Jarvis; `ab8c9db84`). Rung 2b.1a branch is at `9b3d598f7` with the guard byte-identical to main; there `trust_store_private` fails at its first write (the unchanged guard does not arm a type-2 volume), `trust_store_power_cut` passes. Banked: 897 (Wi-Fi scan layer: two points left, Seat R). Out: 898 (revoke round 3 fix, Atlas on Astra; `be4f91e51`). T0c parts 1, 3a and 3b cleared at `57d945783` on `claude/ot128-t0c-hardware-facts` (relays 872, 887, 882, 888 + PM check of the settle-timeout commit); the PR waits for #213 to land and for the CI queue. The prints-under-locks audit is on main (`8373eefe8`): every kernel print writes the UART with interrupts off for the whole line; Seat J writes the design for a buffered serial path. I3b-0 cleared at `c558e971e` (relays 871, 889 + PM check of the probe requirement); its PR body draft with the Weakened section is `Plans/DRAFT-PR-2026-12-13-ot127-i3b0.md` on `claude/ot127-i3b-pr-body` at `0ad0df5dc`. Banked: 896 (socket-close build still open after three rounds; the remaining defect is structural: more than one remover of a connection, so a pending TIME-WAIT retirement can be pre-empted; Seat D). Out: 897 (Wi-Fi scan layer fix round, Atlas; `36492cd80`). Note: seats report the close-gate script flags STALE BASE when main gains docs-only commits while it runs; by the docs-only tree-identity rule they may run its host steps directly and say so. **Rung 2b.1a landing state:** cleared content is the tree at `be469b625` (the type version with no guard change), but the two trust-store scenarios do not pass there, because the unchanged guard will not arm a type-2 volume for writes. So rung 2b.1a cannot land until the write-guard design is settled and J.c. agrees a guard change. The guard part is isolated as `32f2e6e92` then `71533269d` (rewritten so the feature-off kernel compiles the same code; relay 892 read the earlier form). Seat Q measured the kill-switch cost of the newer-release diagnosis: +256 bytes of code with default features, +320 code and +192 read-only data with the boot path that prints it. Out: 896 (socket-close build, third round, Jarvis on Astra; `c46230024`). Banked: 895 (#234 C1 and C2: four fails, Seat K). CP-117 is on main (`d5ed40c68`). Banked: 894 (H2 behind Home cleared at `ac6de254d`). CI queue at 07:45 UTC: 27 queued, eight running. Out: 895 (#234 C1 and C2, Chad; `16430d163`). Banked 07:50 UTC 12-13: 887 (T0c part 1: one item open, Seat N), 889 (I3b-0 notes: two points, Seat M), 890 (I3b-1: six fails, Seat M), 891 (2b.1a r2 and the type version cleared at `5a40aa46f`, except the guard lines), 892 (write-guard type-2 change FAILS), 893 (revoke round 3: one finding open, Seat L). Out: 894 (H2 behind Home, Chad; `ac6de254d`). Rung 2b.1 (floor reset + root-authoritative epoch) cleared at `b0c748794` on `claude/ot129-pq-2b-1` (relays 847, 866, 884 + PM check that the last commit is the one test and the report); the plan's fourth stated limit is at `d87605d05`. #234 has C1 (the eth0 on-screen summary, `e7885f4b1`); its review waits for C2. Out: 893 (revoke round 3, Atlas on Astra; `03a56e64d`). Seat R's AR9565 design skeleton is at `40e4f46a3` on `claude/ot131-ar9565-design` (the 802.11 side, no build; its review waits for the first Lenovo photo). Banked 07:35 UTC 12-13: 885 (socket-close build still open, third round, Seat D), 886 (Wi-Fi scan layer: four fails, Seat R), 888 (T0c 3a+3b cleared at `cfbb2416a`, subject to 887). Out: 891 (2b.1a r2 re-check, Janus; `5a40aa46f`), 892 (the write guard's two-line change, Jarvis; `fd9e175b5`). **For J.c.:** Seat Q's type-version commit changes the block write guard (with the trust-store feature it also recognises a type-2 NeoFS superblock). It does not land without his word, whatever relay 892 says. Out: 889 (I3b-0 notes and capture, Atlas; `025644103`), 890 (I3b-1 token rate, Chad on Sol; `41c80dc47`). Out: 887 (T0c part 1 fix round, Janus on Sol), 888 (T0c 3a+3b fix round, Atlas); both on `claude/ot128-t0c-hardware-facts` at `cfbb2416a`. Out: 886 (Wi-Fi scan layer step 1, host only, Atlas; `d2654002c`). New PRs: #247 and #248 (lend-hang fix, stacked; opened before the hold reached Seat L). Banked: 884 (policy-epoch rule cleared at `02923754c`; one test to add, Seat Q). Out: 885 (socket-close build fix round, Jarvis on Sol; `6bf7def6d`). Lenovo network THINK cleared at `85746bb0f` (relay 877 + PM check: the fallback ladder and the on-screen diagnosis gap are stated; Monday may end with photos and no lease). **PM ruling:** Seat K builds C1 (an eth0 evidence summary on screen) and C2 (a flag that holds the evidence on screen in the Lenovo image) as two commits on #234, each with a narrow review, so one landing carries them. **CI queue (07:10 UTC 12-13):** 39 runs queued, four running at a time, about two hours each under contention; 14 full PR runs sit ahead of #207's landing run (fired 06:07, not started). Kernel PRs are full-alone, so they cannot share a landing run. PM hold: no new PRs are opened until the queue drains (cleared and waiting: lend-hang at `f4d9fce4b` / `bf3740eff`, K0 at `b7a1f589b`, I3b-0 at `c899f2b7b`, runner status at `2171fe217`). The PM tried to defer the queued runs of PRs that cannot land for many hours (ids kept in the scratchpad file `deferred-runs.txt`); the call was refused by the permission check, so it waits on J.c. Banked 07:10 UTC 12-13: 880 (#231: one item open, control isolation, Seat O), 881 (lend-hang fix cleared; Seat L opens the PRs), 882 (T0c 3a+3b: three fails, Seat N), 883 (speech S0 #246: attribution, Seat O). Out: 884 (policy-epoch rule, Jarvis; `02923754c`). Out: 883 (speech S0, PR #246, Chad; `a4f5ea0ef`). New PRs: #245 (OT-132, stacked on #209, cleared), #246 (speech S0, host tooling). Seat R builds the chip-independent Wi-Fi scan module, step 1, host only. Banked 07:00 UTC 12-13: 877 (Lenovo network THINK: fallback and failure diagnosis missing, Seat K), 878 (2b.1a r2: fixture not committed, two doc corrections, Seat Q), 879 (K0 build cleared at `b7a1f589b`; PR after #233 and #214 land). #234 (Lenovo run image) cleared at `d933b9242` and is first in chain7 once chain6 ends and its PR run 49078604251 is green. Frame-audit fix is PR #244 (Seat Q). Out: 882 (T0c 3a+3b, session-start side and two-boot scenario, never booted, Atlas; `78d65f1ac`). Speech THINK cleared at `74c0a2049` (relays 833, 868 + PM check: the maintainer of the vendored out-of-vocabulary model is named, the two notes taken). Speech S0 (hand-labelled fixtures, host only) may start after Seat O's two audio follow-ups. Out: 881 (lend-hang slow retry, Janus; `bf3740eff`). Out: 880 (#231 capture cell, strict again, plus the lap-clock and indicator-thread fixes, Janus on Sol; `09305306f`). Out: 879 (K0 identity fix, Chad; `b7a1f589b`). Socket-close THINK cleared at `6da2192b6` (relays 840, 861, 869 + PM check of the TIME-WAIT pressure analysis: a peer can fill the table under stated conditions; recorded rule: the first remotely reachable listener gets a per-listener quarter of it). The socket-close BUILD is not cleared (relay 874 FAIL); its range is now `1240b32ca..46c3c5734`. Out: 878 (rung 2b.1a r2, Janus on Sol; `99e03977f`). **PM rulings for Seat Q (2026-12-13):** build the superblock type version 2 ("may hold a kernel-owned record"; a higher version with a valid checksum reads as "installed by a newer release"), under J.c.'s accepted one-way format change; build the root-authoritative policy epoch on rung 2b.1 now as its own commit. Banked 06:50 UTC 12-13: 874 (socket-close build FAIL, blocking double orphan reservation, Seat D), 875 (#236 cleared at `ee94aa5af`), 876 (OT-132 cleared at `e5776247a`). Out: 877 (Lenovo network THINK, Atlas; `892e1c1c0`). Banked 06:45 UTC 12-13: 872 (T0c build part 1: four fails, Seat N), 873 (#234 PCI line: add a cap, Seat K). Frame-audit fix cleared at `c3c63242a` (relays 853, 867 + PM check of `c880763ab..c3c63242a`: the replacement sequence is a scenario leg with a control, and the panic names the bound); Seat Q runs the close-gate and opens the PR. Out: 876 (OT-132 round 5 re-check, Janus on Astra; `e5776247a`). Out: 875 (#236 rebase conflict re-check, Janus; `ee94aa5af`). **Seat J opened eight PRs 2026-12-13, landing order:** #236 stale front (main), #237 pointer order (main), #238 park rule (main), #239 H6 (on #238), #240 Super+G (on #238), #241 H3/H4 ticks (on #238), #242 sak-lock guard (main), #243 ordered checks (on #237). #236 needs relay 875 before it lands; the others were replayed without conflict. Out: 874 (socket-close build, Jarvis on Sol; `8412d15e8`). #211 and #212 PR runs green. Out: 873 (#234 new commit `4e364f633`: a PCI line for every driverless network device, Chad). Banked 06:35 UTC 12-13: 869 (socket-close THINK: one analysis to add, Seat D), 870 (K0 build: nine pass, identity not enforced by the API, Seat D), 871 (I3b-0 cleared at `c899f2b7b`). Out: 872 (T0c build part 1, SMP core, Janus on Sol; `9887d4e57`). Runner status cleared at `2171fe217` (relay 863 + the timeout fix, PM-checked: the diff validates the timeout and refuses origin calls with no `timeout` program); its PR follows #210. J.c. sent the Lenovo base label: the Wi-Fi card is a Qualcomm Atheros QCNFA335; Seat K has it (the serial number in the photo is not recorded anywhere). Out: 871 (interface I3b-0 build, Atlas; `c899f2b7b`). Banked 06:20 UTC 12-13: 867 (frame audit: a unit test and a message to fix, Seat Q), 868 (speech THINK: cleared once the maintainer is named; PM ruling: the OT-126 speech lane maintains the vendored out-of-vocabulary model). **J.c. 2026-12-13:** wants the Lenovo on Wi-Fi; power brick arrives Monday; see Seat K network THINK (`docs/THINK-2026-12-13-lenovo-80e3-network.md`, in progress). K1 is PR #235 (opened by the PM; Seat D's create call was refused). Out: 869 (socket-close THINK, TIME-WAIT 60 s and its cap, Janus; `56bbf2f50`), 870 (K0 holder-rule build, Chad; `2ce6b16f1`). **Landed:** #206 as `04781f9f5`; #207 landing run live. Banked 06:05 UTC 12-13: 863 (runner status, one point open, Seat P), 864 (#234 cleared at `02664b69b`), 865 (OT-132 round 5: one docs mismatch, Seat R), 866 (floor reset cleared at `033a24000`). Out: 868 (speech THINK r2, Chad; `2003e5323`). Held: the #231 re-check (`4bd7a25f0..a9c6be0b4`) until Seat O answers the tighten-the-cell instruction. Out: 866 (floor-reset test fix, Jarvis; `033a24000`), 867 (frame-audit fix, Janus; `5c7d5bc3f`). Out: 865 (OT-132 round 5, Janus on Astra; `e4278fea8`). Banked 06:00 UTC 12-13: 859 (T0c THINK cleared at `edcce124f`), 860 (K1 build cleared at `ce924e215`, source review; Seat D opens the PR), 861 (socket-close THINK: cleared once TIME-WAIT is 60 s and stated as a deviation), 862 (R3B cleared at `bc41fea72`). Out: 864 (Lenovo run image re-check, Chad; `02664b69b`). I3b THINK cleared at `832786935` (relay 858 + the one-row fix, PM-checked); Seat M is building I3b-0. Out: 863 (runner status re-check, Atlas; `b79caa4be`). Out: 862 (R3B overrun ordering, Janus; `bc41fea72`). **Landing:** chain7 (waits for chain6, then #215, #233, #211, #217, #216, #212, #214, #218, #220, #213, one at a time, each after its own PR run is green). Banked 05:50 UTC 12-13: 855 (Lenovo image, three fails, Seat K), 856 (capture cell, three fails, Seat O), 857 (#233 cleared at `72684e60b`; holder rule r4 cleared at `5d7e8121b`), 858 (I3b THINK cleared once the Apple prior-art row is fixed, Seat M). Out: 860 (K1 build fix round + THINK r5, Jarvis on Astra; `ce924e215`), 861 (socket-close THINK r3, Janus; `7f59858ae`), 859 (T0c THINK r5 narrow re-check, Janus; `edcce124f`). Banked 2026-12-13: 847 (floor reset passes; one test fix, Seat Q), 851 (model-delivery THINK cleared at `c6167ef77`), 852 (T0c open in part, Seat N), 853 (frame audit, three fails, Seat Q), 854 (runner status, four fails, Seat P). **PM ruling (relay 847 item 9):** the policy epoch becomes root-authoritative (a manifest's epoch must equal its authenticated root's epoch); no recovery path is designed because nothing is installed anywhere yet. Outstanding: 858 (interface I3b THINK r2, Chad; `2a5ae80dd`), 857 (the exact lookup's new commit, PR #233, and the holder-rule THINK r4, Atlas), 856 (the capture-cell change, PR #231, Janus; `86d92ddd9`), 855 (the Lenovo run-image workflow, PR #234, Chad), 854 (the runner's status markers, Atlas; `07b30f5eb..1ad79541d`), 853 (the frame-audit fix, Janus; `dd47c3af8..70376f107`), 852 (T0c THINK r4, Janus on GPT-6-Astra; `70c7d0b08`), 851 (model-delivery THINK r2, Jarvis; `c6167ef77`), 847 (the anti-rollback floor reset build, Jarvis; `bd59f17f6..5eb2d5a25`), With the seat: 842 (K1 build: six failed items, not boot clearance; D), 843 (OT-132 round 4: two points on containment reporting and the EHCI release; R), 845 (audio R3B: a pending -EPIPE must come before new samples; O), 840 (socket-close THINK: five design fails; D), 833 (speech THINK: the survey dates, the text-to-speech licence picture, the cost count and the oracle contract; O), 827 (rung 2b.1a THINK: four design points before any freeze; Q), 825 (lend-hang fix: one stale pitfall line, then the narrow re-check of the slow retry; L), 824 (rung 2b.1: one documentation obligation; the floor reset waits on J.c.; Q), 820 (lend-hang fix: after the 30 s expiry a late grant receive can wait for good; L), #200-#205 (the OT-127 stack no longer merges onto main after #158 and #166 landed: rebase, new PR runs; M), 818 + 816 (EHCI handoff: one comment and the PR body; PCI PR #208: source dates in the trap bank; K), 787 (by-kind transfer rule THINK: the kernel has no trusted module identity at install, since every module but worker and init is named `user-process`; the install path is exercised for one kind only; D), 776 (K1 design: the broker's wildcard capability can listen; in-flight I/O and the peer after a revoke; the scenario; D), 760 + 761 (OT-132 round 2: F6 EHCI under VT-d, a scope cut proposed; F9, F10; four wording items; R), 754 + 755 (revoke round 2: the fsync result after the rename is discarded; stale pending marks with handle reuse can skip the record rewrite; L), 737 (interrupts-off measurement design FAIL twice; parked by the PM in favour of the witness runs plus the syscall survey; L), 724 + 725 superseded by relays 760 and 761 (OT-132 fix round 2; R). PR #115 is review-cleared at `a4f506ad9` on `claude/ot101-entries-lock-rebased` (relay 756, round 5); Seat Q updates the PR head and fires the full head run; it is SMP-core, so it lands alone. PR #206 (Seat J's park-latch fix for the #197 defect) is review-cleared at `50de5b0f2` (relay 731), rebased docs-only to `b1c1ed628` with identical code subtrees; it lands when its own full-tier PR run 47746974418 is green. PR #207 (Seat N's flaky slab-magazine test fix, `656e4d25e`) is review-cleared (relay 734) and lands when its run is green (tools only). Cleared and waiting for landing mode: Seat P's overdue-relay check `07b30f5eb` (relays 836 + 848) and the landing check's stale-folder refusal `da0afcc26` (relays 836 + 848; the last commit is one test, checked by the PM to touch tests only); two PRs, since the landing-check script cannot be stacked on; PR #215, the image A networking fix, at `8d44578c2` (relays 821, 822, 834, 850); the K2 design at `b270c4067` (relay 839; build after K1); MSI clears MSI-X `be18a80bc` (relays 828 + 841; its PR opens after #209 lands); the K1 design at `53caa8d93` (relay 835; its build is in review as 842); the ACPI port-range rule, PR #217 head `d4d14e8d2` (relay 829; the one documentation item was added in a docs-only commit the PM checked); rung 2b.0 with its guard `670e2deec` on `claude/ot129-pq-2b-0` (relays 775, 809, 826); the runner's automatic cleanup `3993811d3` on `backup/relay-runner-cleanup` with the relay-queue lint `7d188e4d1` (relays 817 + 819; two stated limits; Seat P opens its PR now, since J.c. asked for it; the runner on the box must be restarted after it lands); by-kind refusals as one list `d8602104e` on `backup/by-kind-refusals` (relays 796 + 815); H6 lock key without a pointer `1cdaf1b13` on `claude/wm-park-sak` (relays 791 + 813; after the park rule); rung 2b.1 trust record code `faf67bdd7` (relay 809 items 5-7; the design re-check 806 is still out); Seat P's landing board `8cabab3b1` and unbanked-returns script `808e696b2` (relay 807); T0b machine report `5808335e4` on `claude/ot128-t0-tier-picker` (relays 778, 792, 808; the last commit is comments and docs only, checked by the PM against `bc17c68c7`); stale-front fix `955aef71b` on `claude/wm-yield-front` (relays 779 + 797; a fix for a defect on main, its PR opens after #206 lands); audio R3 capture `50d045696` (relays 781 + 782 closed; its console cell's mid-batch strip read stays in the gate list); Seat P's close-gate feature clippy `1c2444e9c` and relay-queue lint `3a0cc08e9` (relay 786 PASS); audio R4A parser `f01201398` (relay 785 PASS); T0a the tier-picker rule `3c8953bcd` with its zero-hash KAT at `82a7fa6f8` (relay 777; the KAT sits on top of T0b's commits, so it lands with or after T0b's fix round), Seat M's Super+G on the park rule `782e4debe` (relay 774; after the park rule), the C0 measurement probe `4384c334f` (relay 769), Seat J's shared park rule `f47fd4a52` (relays 739, 765; opens right after #206), the G1 GPU config-space probe `97d74194e` (relay 771; `971a60f47` plus the docs-only wording fix), Seat J's H3 and H4 park ticks `ddfa1975d` (relay 770; after the park rule), the audio R2A play-race fix `0c9bef8b9` on top of R2A `a92acdc3c` (relay 767), the CCP TRNG `cc52b6a24` (relays 748, 768; after the shared PCI fix), the sak-lock build guard `02c15b0f3` (relay 766), OT-129 rung 2a with the root-version field `832d71da6` / `c5edbbf3b` (relays 750, 751), the ordered-checks fixes `d57633305` (stacked on `78fc473ac`; follow-up: a shared yield/hold token), the pointer-order test fix `78fc473ac` (open first; it removes a landing-run flake), the x87 pointer scrub `b82a2bb65`, FB present `ab8004061`, the product feature guard `dd7f4958`, sparse KV `37c75c4d9`, the EHCI timeout halt `b7747aac5`, audio R3B `4c92c95ad` (after R3). Seats also report on their PRs: sweep PR comments every hour.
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
number. **Updated 2026-12-13:** main's highest is CP-117, which the PM gave to Seat J's park entry on main without reading this list (it had been claimed by Seat K); that is the PM's error, and it cost the audio stack a second renumbering. Claimed now: CP-114 Seat Q (#115); CP-118, 119, 120 Seat R (OT-132, PR #245); CP-121 Seat K (x87 pointer scrub, moved from 117); CP-122, 123, 124 Seat O (the audio stack's entry, the print-under-a-driver-lock entry, the shared-counter entry). CP-115 is free. Next free: CP-125. **The PM reads this list before putting any pitfall entry on main, and adds the claim here in the same push.**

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
