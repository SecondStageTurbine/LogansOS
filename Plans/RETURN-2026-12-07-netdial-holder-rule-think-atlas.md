<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: netdial holder-rule THINK review (atlas)

Reviewed `docs/THINK-2026-12-07-netdial-holder-rule.md` at `8f24460fb` on
`backup/netdial-holder-rule`, against `origin/main` at `2d7c05fd8`. This is a
static design review; I did not run a build, host test, QEMU scenario, or the
full-alone gate. The semantic-search endpoint at `127.0.0.1:8404` was down; I
used direct source reads.

## Checklist

1. **FAIL — module identity provenance and immutability need an explicit rule.**
   Recording the matched boot-module path is the right source, and Limine's
   module bytes have kernel-lifetime storage (`kernel/src/main.rs:289-312`).
   But the current resolver selects the first path ending in the requested
   suffix (`kernel/src/main.rs:295-309`), so a collision can make a `shell`
   request load a different module. The proposed exact-path requirement in the
   THINK would close that route if the stored identity is the actual exact
   match, never the caller's name (`docs/THINK-2026-12-07-netdial-holder-rule.md:37-43`).
   The THINK does not say how other `Process` construction paths receive an
   identity or ensure they remain untrusted: `spawn_user(name, elf_bytes, ..)`
   accepts bytes and a name without module-path provenance, and is used for
   init and kernel smoke/test processes (`kernel/src/sched/process.rs:4810-4828`,
   `kernel/src/main.rs:328-336`, `kernel/src/main.rs:506-507`,
   `kernel/src/test_harness.rs:15131-15136`). Require those paths to set an
   untrusted/unknown identity unless they carry the resolved module path.
   Replacing a module on disk is not a route in this boot-module design: bytes
   come from Limine and remain resident (`kernel/src/main.rs:289-312`).

2. **FAIL — exact matching is sufficient to reject a suffix collision, but
   the proposed host-test coverage is not specified for every staged image.**
   Exact `/modules/neo-<name>` lookup makes a different path with the same
   suffix fail closed. The host test is described as checking staged row
   modules and suffix uniqueness (`docs/THINK-2026-12-07-netdial-holder-rule.md:41-43,112-114`),
   but it does not define an inventory covering every scenario image. xtask
   stages scenario-specific modules through multiple conditional paths
   (`tools/xtask/src/main.rs:10173-10203`, `tools/xtask/src/main.rs:30731-30742`);
   a test over only the base Limine list would miss test images. Tie the test
   to all generated staged configurations, including scenario modules.

3. **FAIL — the scenario does not demonstrate the claimed refusal ordering or
   the full table.** The “wrong donor” leg yields `EPERM` with the feature on
   and off because the broker copy lacks `GRANT`; that equal result cannot
   prove the holder rule ran before the rights check (`docs/THINK-2026-12-07-netdial-holder-rule.md:125`).
   The scenario itself says row 4 is not compiled, and has no shell-to-Arthur
   row-2 grant leg (`docs/THINK-2026-12-07-netdial-holder-rule.md:121-127`).
   It needs a control that would succeed absent the holder rule for each
   refusal it claims to prove, and coverage for the allowed row-2 path if it
   is presented as validating the four-row table.

4. **FAIL — the tuple rule cannot be evaluated in full at `SYS_GRANT` or
   `SYS_TRY_GRANT`.** The four row decisions are sensible: shell needs `GRANT`
   to pass scoped caps to Arthur; Arthur receives no `GRANT`; the broker must
   lack `GRANT`; and the worker allowance is test-only
   (`docs/THINK-2026-12-07-netdial-holder-rule.md:56-72`).
   Stripping `GRANT` while constructing the spawned child copy is atomic with
   installation and leaves no intermediate child copy with the bit
   (`docs/THINK-2026-12-07-netdial-holder-rule.md:63-69`).
   However, donor-side grant syscalls know the donor, channel, and source
   handle, then queue a payload; the recipient PID is supplied later by
   `SYS_RECV_GRANT` (`kernel/src/arch/x86_64/syscall.rs:9413-9482`,
   `kernel/src/arch/x86_64/syscall.rs:9485-9498`). The pair
   shell-to-Arthur is only knowable in `complete_grant`, where the recipient is
   available (`kernel/src/sched/process.rs:4209-4259`). Specify the split:
   reject disallowed donors before rights checks in grant syscalls, then
   enforce the full donor/recipient row before install in `complete_grant`.
   As written, “anything else” cannot be enforced as a full tuple at each
   donor-side syscall.

5. **PASS — no existing security decision reads `Process::name`.** The only
   direct `p.name == "worker"` checks found are feature-gated kill-test hooks
   (`kernel/src/sched/process.rs:5919-5937`), not production authorization.
   Related issue: the installer inheritance gate authorizes by the requested
   child name (`kernel/src/arch/x86_64/syscall.rs:2144-2149`,
   `kernel/src/arch/x86_64/syscall.rs:10367-10372`), not by `Process::name`;
   consider resolving that policy against the exact module path too.

6. **PASS for the stated concurrency and kill-switch claims, with one standing
   dispatch omission.** CP-87 is sound if module identity is immutable: the
   recipient remains pinned while `CAP_GRAPH` spans lookup through install
   (`kernel/src/sched/process.rs:4224-4259`). A pure decision helper adds no
   lock, and the policy introduces no driver or DMA path
   (`docs/THINK-2026-12-07-netdial-holder-rule.md:131-135`).
   Gating the new checks off leaves today's rights-only transfer decisions;
   current spawn and grant paths enforce rights without this holder policy
   (`kernel/src/arch/x86_64/syscall.rs:2191-2199`,
   `kernel/src/arch/x86_64/syscall.rs:9431-9470`). The `Process::module` data
   field itself must not affect authorization while disabled
   (`docs/THINK-2026-12-07-netdial-holder-rule.md:104-107`).
   The standing dispatch also requires prior-art review for a new kernel
   policy feature; the THINK contains no prior-art survey with licences and
   dates (`docs/THINK-2026-12-07-netdial-holder-rule.md:1-150`).
