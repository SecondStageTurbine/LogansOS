<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN — Relay 550 — audio R1B code and syscall review (Chad)

MODEL: Codex (GPT-6). EFFORT: high. This change adds syscalls and a playback DMA path, requiring review of the ABI and hardware failure paths.

Reviewed only `c6507c622175f485bac0b289207cd9b6240ec5e7..ce1bea20f0a4eeafe89a8058256c89d886878a71`
on `claude/ot126-audio-r1b`. Dispatch: `Plans/DISPATCH-2026-12-05-relays-550-551-audio-r1b.md`,
Section 550. RETURN branch: `codex/r1b-review-chad`, created with the dispatched command from
`origin/main` at `ebcb82920e254460db72850ce715ee22cdb6ae90`. All implementation references below
are line numbers at the reviewed head, not at the RETURN branch.

**Overall: FAIL. Items 1, 4, 5 and 6 need correction. Items 2, 3, 7, 8 and 9 pass by the
inspection and host-test evidence described below.** In particular, a successful WAV fixture does
not cover ordinary close, quota refusal or the hardware failure paths identified here.

Read the design's ABI, stream, teardown and oracle requirements and the three earlier R1A RETURNs.
RAG health at `http://127.0.0.1:8404/health` refused the connection; used direct reads and exact
symbol searches. Exported the reviewed head's two host crates, audio sources and PCM fixture to
an isolated temporary directory, with a minimal workspace manifest supplying the inherited package
version/edition. Ran `cargo +nightly-2026-04-16 test --workspace --offline` there: **64 audio logic
tests and 18 WAV-oracle tests passed**, no failures. Source and tests were unmodified. No kernel
build, QEMU, close-gate, disk reclaim or feature-off ELF equality run was performed for this
docs-only relay. Failure inputs below are source-derived reproductions to add to the gates;
they are not claimed as independently executed guest tests.

1. **FAIL — numbers and argument layout match; budget-failure result does not.**

   The numbers are exactly `0x1D0` through `0x1D3`
   (`kernel/src/drivers/audio/abi_logic.rs:16`); the dispatch arm lists only those four and passes
   all six argument registers (`kernel/src/arch/x86_64/syscall.rs:1526`). `0x1D4` reaches the
   fallback `ENOSYS` (`syscall.rs:1581`). Unused registers are checked before handle lookup
   (`syscall.rs:10723`), and a handle wider than u32 is refused rather than truncated
   (`syscall.rs:10733`). Open/write use three arguments, control/query two. The errno values
   are `ENODEV=-19` and `ENOTSUP=-95` (`kernel/src/errno.rs:53`, `errno.rs:66`), mapped at
   `syscall.rs:10705`. Actions, selectors and saturating query values match the design
   (`abi_logic.rs:207`, `abi_logic.rs:228`, `abi_logic.rs:457`).

   However, the design §3.2 specifies **ENOMEM for allocation/budget failure**. Audio open maps
   every `install_cap` error to EBADF (`syscall.rs:10818`). With `obj-quota`, installation can
   return the distinct `InstallCapError::Quota` when charging the stream fails
   (`kernel/src/sched/process.rs:3745`).

   Concrete input: enable `audio-hda` and `obj-quota`; give a process a valid SUBMIT playback
   cap but insufficient remaining object budget for the stream, with no competing stream.
   Call `audio_open(cap, valid_config_ptr, 32)`. Expected ENOMEM (-12); this path abandons the
   new slot and returns EBADF (-9). Preserve the quota error when translating installation
   failures. The close-contract failure is separately covered by item 5.

2. **PASS — config and PCM are copied into bounded kernel storage before use.**

   Open requires `config_len == 32`, validates the 32-byte user range, and copies exactly 32
   bytes into a local array before parsing (`syscall.rs:10785`). The parser rejects any other
   slice length before indexing (`abi_logic.rs:104`). Write checks frame-byte multiplication
   and the signed-size limit before touching memory, then limits the copy to at most 480
   frames / 1,920 bytes (`abi_logic.rs:188`, `syscall.rs:10841`). Its stack buffer is exactly
   that size; the driver receives only the successfully copied slice (`syscall.rs:10853`).
   Zero frames validate authority without dereferencing PCM (`syscall.rs:10845`).

   `validate_user_buf` uses checked addition and enforces the user-half end bound
   (`syscall.rs:1689`); `user_copy` uses the fault-recovering copy and returns EFAULT on a
   failed copy (`syscall.rs:1770`). Thus neither config nor PCM parsing reads beyond the
   accepted copy, and the PCM copy is never larger than `frames * 4`. The obsolete comment
   at `syscall.rs:1630` does not describe the fault-recovering helper actually used here.

3. **PASS — the config layout and malformed/unsupported split match the specified bytes.**

   `parse_config` decodes offsets 0/2/4/5/6/7/8/12/16/20/24 directly as little endian
   (`abi_logic.rs:108`). It validates version, size, reserved fields, direction, the defined
   S16LE format code, channel bounds, nonzero geometry and checked u32 ring size before
   deciding support (`abi_logic.rs:120`). Valid capture or another rate/channel/period
   geometry returns NotSupported; only 48,000/stereo/480/four returns a config
   (`abi_logic.rs:150`). Errno translation is EINVAL versus ENOTSUP (`syscall.rs:10714`).

   The literal 32-byte fixture is the design's exact sequence
   (`tools/audio-hda-logic-tests/src/abi_tests.rs:10`), checked independently against both
   parsing and encoding (`abi_tests.rs:34`). Malformed and valid-but-unsupported cases,
   including malformed fields taking precedence over capture support, are exercised at
   `abi_tests.rs:76` and `abi_tests.rs:140`. These tests passed.

4. **FAIL — the pure queue has the expected states, but driver failure paths break their meaning.**

   START's two-period threshold is correctly enforced (`abi_logic.rs:353`), including a
   959-frame refusal and 960-frame acceptance test (`abi_tests.rs:202`). STOP, underrun,
   restart and terminal FAILED behavior are encoded at `abi_logic.rs:382`, `abi_logic.rs:412`,
   `abi_logic.rs:429` and `abi_logic.rs:444`. The following integration paths bypass those
   guarantees:

   - **Quarantine can leave the live stream reporting RUNNING or STOPPED.** Playback service
     and syscall serialization take `ctrl.play` out before processing it (`hda.rs:1408`,
     `hda.rs:1495`). `quarantine` calls `fail_stream` (`hda.rs:654`), but `fail_stream` only
     searches `self.play` (`hda.rs:1399`), which is None in those paths. The local playback
     object is then restored without changing its queue. Concrete input: open, queue two
     periods, START, then inject SDSTS.DESE before a service pass. `hda.rs:1428` quarantines
     the controller; `audio_query(stream, STATE)` still returns RUNNING (1) through
     `hda.rs:1645`, instead of FAILED (3). Similarly, a failed explicit STOP first marks
     the local queue STOPPED (`hda.rs:1623`) and then quarantines without marking it FAILED.
     Fail the detached slot explicitly, or restore it before applying controller failure.

   - **Underrun/lost-progress stop failure is discarded.** Both service branches ignore
     `hw_stop`'s boolean (`hda.rs:1448`, `hda.rs:1468`), although that boolean is the RUN
     readback result (`hda.rs:1359`). Concrete input: START a stream, make SD_CTL.RUN
     remain set when cleared, and delay service by six ticks with `debug_stall_service(6)`.
     The elapsed-time branch sets XRUN and ignores the failed hardware stop. The
     controller remains Running with no quarantine while RUN remains set. The existing
     `debug_stuck_stream(true)` seam can also exercise the discarded false result, though
     it does not itself keep the hardware bit set. Propagate failure into FAILED/quarantine
     before permitting restart.

   - **START can succeed after an unmute verb quarantines the controller.** `hw_start`
     ignores `mute(play, false)`'s result and unconditionally writes RUN (`hda.rs:1349`).
     Concrete input: open and queue two periods on a route with an amp; make codec replies
     time out through the permitted recovery attempt when START unmutes it. `verb`
     quarantines on the terminal failure (`hda.rs:578`), but `hw_start` then writes RUN and
     `control` returns success (`hda.rs:1621`, `hda.rs:1630`). Return an error and preserve
     FAILED without starting the descriptor after the verb failure.

   Here and below, `hda.rs` means `kernel/src/drivers/audio/hda.rs`. These findings concern
   the new driver integration, which the pure queue tests do not execute.

5. **FAIL — second-open exclusion works, but public close never releases an audio handle.**

   `hda::open` serializes the slot and returns Busy while its object is alive
   (`hda.rs:1515`); dead slots are torn down before replacement (`hda.rs:1527`). Actual
   table removal would release the audio reference (`process.rs:2095`, `process.rs:2342`),
   and the last reference kills the stream (`kernel/src/drivers/audio/stream.rs:65`).

   The missing link is `SYS_CLOSE`. Its acceptance predicate lists File/Channel, optional
   NetDial/Pipe, and `closes_object` (`syscall.rs:7870`). None of `closes_object`'s feature
   variants accepts AudioStream or AudioPlayback (`syscall.rs:7905`, `syscall.rs:7917`,
   `syscall.rs:7921`). `process::close_handle` returns EBADF before removing a refused kind
   (`process.rs:3641`). Slot 1 is additionally blocked by the stdout special cases
   (`syscall.rs:7846`, `syscall.rs:7858`).

   Concrete input: with a valid playback cap, call `s = audio_open(cap, cfg, 32)`; a second
   open returns EBUSY as expected. Now call `SYS_CLOSE(s)`: it returns EBADF, leaves the
   stream installed/alive, and another open still returns EBUSY. This also fails when `s`
   is at least 2, independently of stdout handling. The fixture uses revoke
   (`userland/neo-init/src/main.rs:11556`) rather than proving ordinary close. Add audio
   kinds to the public close path, including its reserved-slot handling, and gate
   open/close/open through the public syscalls.

6. **FAIL — Depak note 1 is closed; note 2 is only partially closed.**

   **BDL PASS:** the controller holds `bdl_addr: FencedDmaAddr` (`hda.rs:510`); bring-up
   fences the complete allocation (`hda.rs:835`). The production programming boundary
   accepts a `FencedDmaAddr`, fences all `(LVI+1)*16 = 64` bytes again, and only passes that
   address into the pure register writer (`hda.rs:1291`). PCM is fenced as a complete
   7,680-byte span before descriptors are written (`hda.rs:839`, `hda.rs:1167`). The source
   check enforcing the production BDL boundary passed (`tests.rs:1134`).

   **Response matching FAIL:** the added vendor-response fence is conditional on finding
   the codec in `self.codecs` (`hda.rs:571`). A codec is added only after the entire
   `identify(cad)` call completes (`hda.rs:923`, `hda.rs:934`), so recovery during that
   codec's vendor/revision/subnode/function-type reads skips the fence entirely. The
   retried send still accepts the first solicited response with the same codec address
   (`kernel/src/drivers/audio/hda_logic.rs:519`), regardless of which command it answers.

   Concrete ordered-response input during first identification of codec 0: vendor succeeds;
   the revision query times out; rings restart; the retry receives the abandoned revision
   reply `0x00100101`. Deliver the retry's own revision reply only after the next root
   subnode query has been posted. It is accepted as that query's answer, decoded as
   start=0x10/count=1, and the real subnode reply `0x00010001` can then satisfy the
   function-type query at node 0x10. Every reply is solicited, from codec 0, and ordered;
   a different verb's response is nevertheless consumed. Deliveries occur after each
   following command is posted, so the idle drain cannot remove them in advance.

   Establish a safe recovery rule before a codec's identity is fully cached, or refuse
   recovery there. The existing fence test covers a known vendor, including the fact that
   an unfenced send accepts a stale same-codec reply (`tests.rs:1184`, `tests.rs:1197`);
   it does not cover this skipped-fence identification path. `tests.rs` here means
   `tools/audio-hda-logic-tests/src/tests.rs`.

7. **PASS — MSI-disable readback failure now prevents clean stop and causes quarantine.**

   `pci::disable_msi` clears Enable and returns its readback
   (`kernel/src/drivers/pci.rs:830`). `stop_engines` includes that result in `stopped`,
   rather than just logging failure (`hda.rs:629`, `hda.rs:634`), and ANDs in the engine
   stop results (`hda.rs:635`). `stop()` releases spans only when that aggregate is true;
   otherwise it quarantines and retains them (`hda.rs:1119`, `hda.rs:1133`). This closes
   the specific boolean-propagation issue in Janus's re-check. The retained IDT handler
   has its documented late-interrupt disposition; this dispatch does not require IDT
   removal. MSI readback conclusions are source inspection, not an injected hardware run.

8. **PASS — kernel audio paths compile out and all five IDs fall through to ENOSYS.**

   Driver module inclusion is gated (`kernel/src/drivers/mod.rs:16`), as are init/service
   calls (`kernel/src/main.rs:875`, `main.rs:936`), syscall imports/arm/implementation
   (`syscall.rs:463`, `syscall.rs:1526`, `syscall.rs:10697`) and both handle variants
   (`process.rs:1113`, `process.rs:1119`). The playback-root feature implies `audio-hda`
   (`kernel/Cargo.toml:429`). With it off there is no new audio driver, state, dispatch or
   root grant; `0x1D0..=0x1D4` all use `syscall.rs:1581`. The added errno/kind constants
   do not add a kernel execution path. This is a source-level pass, not a claim of the
   design's four-build loadable-byte equality proof. Userland libneo exposes its ABI and
   fixture modules unconditionally (`userland/libneo/src/lib.rs:55`); the kernel driver
   kill-switch does not remove those library source modules.

9. **PASS — the required byte expectations and WAV verdict are independently specified.**

   Config and four-frame PCM expectations are literal design bytes
   (`abi_tests.rs:10`, `abi_tests.rs:19`), with separate parsing/encoding and LE sample
   checks (`abi_tests.rs:34`, `abi_tests.rs:45`). The WAV parser has an independent
   hand-laid RIFF fixture (`tools/audio-wav-oracle/src/tests.rs:15`). The production
   oracle parses the captured file and checks fixed design thresholds, channel activity,
   RMS, spectrum and duration (`tools/audio-wav-oracle/src/lib.rs:53`, `lib.rs:202`);
   it does not import the driver's writer, ABI parser, guest logs or guest tone table.
   Recovery expectations use a separate floating-point sine generator
   (`lib.rs:329`), checked against the guest's integer asset (`tests.rs:214`).

   The oracle tests import the guest fixture to construct the reference capture
   (`tests.rs:64`) and verify its committed hash (`tests.rs:72`); that is test input,
   not a shared production verdict implementation. Silence, wrong rate/pitch/duration,
   swapped channels, dual mono, gaps, clipping, truncation and recovery replay/resume
   negatives all passed their rejection tests. Independence passes; no actual captured
   guest WAV was independently generated or checked in this relay.
