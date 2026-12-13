<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: OT-128 T0c hardware-facts THINK

**Relay:** 823 (re-queue of 803)  
**Read:** `backup/ot128-t0c-think` at `9246d0d8c`, based on T0b `be385d446`; reviewed the named commit, not a later tip. This is a design review; T0c has no implementation at the reviewed commit.

## Checklist

### 1. Identity versus health — **FAIL**

§2.1 is right to fingerprint the firmware-reported CPU count (A) and report the admitted count (B) separately. A failure to start a core is boot health, not a topology change, and must not by itself shrink the stored tier.

But §2.2 fingerprints the feature intersection over admitted CPUs. If a heterogeneous machine has one lower-feature AP and that AP misses the bring-up deadline on one boot, the admitted set excludes it and the intersection gains its feature on that boot. The reverse occurs if admission changes in the other direction. Thus the same hardware can produce different identity facts and a spurious `Shrank`/`Grew`/`Mixed`, potentially invalidating a stored speed or prompting again. Keep the count split, but define feature identity independently of transient admission (for example, a stable reported-CPU feature census) or explicitly exclude degraded boots from committing identity facts. The existing T0b code confirms its instantaneous intersection is over CPUs whose ready bits are read (`kernel/src/machine_report.rs:92-118`).

Also specify whether A means the raw firmware count or the kernel-supported count: T0b's `reported_cpu_count()` is clamped to `MAX_CPUS` (`kernel/src/machine_report.rs:105-106`). That is a bounded kernel view, not necessarily the full firmware-reported topology.

### 2. Freeze — **PASS, with a defined late-AP distinction**

§2.3 calls for a one-time freeze after `bring_up_aps()`, and says the frozen A, B, and feature values never change. If the v2 reader only runs after that freeze completes, later v2 readers of those frozen fields see the same values. The design also expressly accounts for an AP that becomes ready after the freeze: it may appear in the live T0b “up now” count D, but it is not added to frozen admitted count B. That is a late-ready AP, not a CPU admitted after the freeze.

The boundary must be published as a completed snapshot: make sure no reader can observe a partly initialized set of separate write-once atomics. Also keep the report's live fields (RAM/free bytes, D) conceptually separate from the frozen identity fields; those live measurements can change between calls. The existing boot call is immediately after `bring_up_aps()` (`kernel/src/main.rs:926-930`); the existing live CPU count is explicitly a snapshot (`kernel/src/machine_report.rs:92-118`).

### 3. `SYS_MACHINE_REPORT` v2 — **FAIL on the requested byte oracle; PASS on compatibility shape**

§2.3 gives the v2 append offsets and sizes (40/44/48/52), and correctly proposes exact-length dispatch: 40 bytes remains v1 and 56 bytes selects v2. That leaves a v1 caller unaffected if the implementation keeps the current 40-byte encoder/decoder contract (`kernel/src/machine_report_logic.rs:9-20,49-89`; syscall currently accepts exactly v1 length, `kernel/src/arch/x86_64/syscall.rs:8978-8990`).

However, the THINK does not give the requested independent, hand-laid v2 byte example. It promises a future test oracle and a field-offset table, but no concrete 56-byte sequence with sample values and little-endian bytes. Add that worked record to the THINK so it can serve as an implementation-independent oracle; include the reserved-zero and wrong-length cases.

### 4. Field comparison and 1 GiB RAM band — **FAIL on a remaining false hardware-change case**

§§2.2, 2.4 reasonably use MiB facts and a `< 1 GiB` tolerance to avoid small firmware-map jitter and preserve direction for real changes. With the stated assumptions, removing a DIMM by 4 GiB while gaining a usable GPU is `Mixed`: RAM shrank and GPU grew. A RAM change within the band is deliberately ignored, so a sub-1-GiB DIMM loss plus a GPU gain becomes `Grew`, not `Mixed`; document that intentional loss of information.

Firmware can reserve substantially more RAM after a firmware update. If usable RAM drops by 1 GiB or more while installed hardware is unchanged, the comparator calls it `Shrank` (or `Mixed` with another change). The stated 4-GiB DIMM step does not bound firmware-reservation shifts. This can prompt as hardware change and discard a valid measurement. Either justify a bound on reservation drift for supported firmware or retain/compare another stable installed-memory fact. Also state whether exactly 1 GiB counts as same; the prose uses “less than” while the checklist wording says “equal within 1 GiB.”

### 5. Change handling and persistence — **FAIL on presentation-before-observation**

§3.1's safety policy is sound: resolve a shrink against current fit and features before opening/loading the larger model, keep the pin, and run Q when it no longer fits. Growth remains a proposal until the larger tier is measured on the new facts (§§3.1-3.2). This preserves the T0a fit checks (`userland/tier-core/src/lib.rs:151-164,274-286`); implementation must keep resolution ahead of model loading.

The §3.4 “presented” write point can lose a notice: on a changed boot, render the boot summary, persist the new facts immediately because it was “shown,” then power off/reboot before the owner sees the screen. The next boot compares equal and suppresses the notice. Define presentation as actual owner receipt/acknowledgment, or keep a pending-notice bit until acknowledgment. Conversely, §3.5 explicitly accepts a notice on every dock/undock transition in one-fact-set v1; that is repeated prompting for alternating hardware, though it is a distinct change each time rather than the same unseen change nagging.

### 6. Who can change the tier — **PASS, provided the WM gate is implemented as specified**

This is not enforced by the `Choice` type itself. The existing store has a separate `client_writable` policy, and the WM rejects client writes to keys not listed there; `KeyboardLayout` is explicitly WM-only (`userland/settings-core/src/lib.rs:171-181`), and `OP_SETTING` is accepted only from the Settings app and checks that policy (`userland/neo-init/src/desktop_session/settings.rs:12-20,199-211`). Therefore TierChoice must be added as non-client-writable and changed through WM-owned code. Arthur cannot request it through the client path. There is no per-key writer capability in the store type: picker-only `Raw32` facts and measurement keys are writer ownership by WM/picker code convention unless the picker is placed behind the same trusted WM boundary. The THINK should say this explicitly rather than imply `Choice` provides the authority check.

### 7. Section 7 decisions — **PASS on all nine recommendations; no existing invariant is relaxed**

1. **Fingerprint reported count A; report health B separately — agree.** Separates identity from current boot health; see item 1's feature-intersection caveat. No relaxation.
2. **Append v2 to `SYS_MACHINE_REPORT` — agree.** Length-selected 40/56-byte records preserve v1 callers. No ABI relaxation if 40-byte behavior stays unchanged.
3. **Store fields and compare with RAM tolerance — agree conditionally.** Fields explain changes and support tolerance; resolve the drift ambiguity and firmware-reservation case in item 4. No relaxation of T0a's fit invariant.
4. **Store changed facts once presented — agree only with the acknowledgment correction in item 5.** Avoids repeating an observed decline while retaining an unseen change. As written, “shown” is too weak and can suppress a notice the owner never received. No intended invariant relaxation.
5. **Fall back before loading on shrink; retain the pin — agree.** Maintains “never load what no longer fits” and “never silently alter the owner's choice.” No relaxation.
6. **Propose growth only after measuring — agree.** Preserves the existing decode-speed bar rather than inferring performance from hardware size. No relaxation.
7. **Bind measured speed to facts and discard it on change — agree.** A measurement does not transfer to a different machine configuration. No relaxation.
8. **Defer multiple fact profiles for docks/eGPUs — agree for this rung.** It limits repeated dock/undock notices only after the capability exists; §3.5 is candid that v1 can repeat them. No relaxation of an existing invariant.
9. **Make the tier choice WM-only — agree.** Matches existing WM-only key policy; enforce with `client_writable == false` and the WM's only-writer boundary, not with the enum type. No relaxation.

None of the nine recommendations intentionally relaxes T0a's “a pinned tier runs only if present and fits” behavior or T0b's v1 ABI. Items 1, 3-5 need the clarifications above before their stated guarantees are true.

### 8. Prior-art survey owed by the build dispatch — **OPEN for the build**

The T0c build dispatch should survey both precedents named in THINK §6 and verify the specific claims at source:

- **Windows hardware-change activation:** Microsoft's “Reactivating Windows after a hardware change” and Activation Troubleshooter documentation, especially what counts as a significant change and the motherboard replacement example. This is product documentation, not reusable source; cite the applicable Microsoft terms and retrieval date, and do not claim a component-weighting algorithm unless a primary source establishes it: <https://support.microsoft.com/en-us/windows/activation/reactivating-windows-after-a-hardware-change>.
- **systemd machine identity:** the `machine-id(5)` manual and the upstream systemd implementation that creates/loads `/etc/machine-id`; verify that the normal ID is installation identity and does not track hardware replacement, and separately record the explicit firmware-derived option. Record the source license and last-commit date for any implementation examined: <https://www.freedesktop.org/software/systemd/man/latest/machine-id.html> and <https://github.com/systemd/systemd>.

The Windows documentation describes reactivation after “significant” changes such as motherboard replacement; it does not, by itself, establish the THINK's claim that Windows uses per-component tolerance. The dispatch should test that claim rather than repeat it. The systemd manual says the normal machine ID does not change on hardware replacement and documents fallback sources; the dispatch should distinguish that stable installation identity from a hardware fingerprint. No external code or format is proposed for adoption here.

## Review record

- Read the THINK at `9246d0d8c`, T0b code at `be385d446`, the relevant T0a core and settings-store paths, and the standing dispatch/queue entry.
- The semantic search service at `127.0.0.1:8404` was unavailable; direct source reads were used.
- No build, QEMU run, or tests were run; this is the requested design-only read.
- This RETURN contains repository-relative paths only.
- Cleanup: pending removal of this relay's temporary worktree after the RETURN is pushed.
