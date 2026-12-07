<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Which syscalls run long with interrupts off (survey, 2026-12-07)

A read-only survey of `kernel/src` at `claude/tick-gap-witness` (main 7c3411cd6 plus the witness), for the PM's
question after the tick-stall diagnosis: does a long syscall run IF=0 by default? It does. `syscall_dispatch`
(`arch/x86_64/syscall.rs:1094`, "sc" below) never re-enables interrupts, so a body runs IF=0 unless it turns interrupts on:
usually through the opt-in (`with_interrupts_enabled`, `vfs_body_if_on`), but not always. SPAWN's shootdown
quiesce/resume and a few direct crate calls (`mm/inference_stack.rs:377,380`, `acpi/power.rs`, `rtc.rs:190`) flip
IF directly (Atlas 737), so "every IF-on syscall body uses the opt-in" is too strong. This is an inventory to decide per-syscall vs default-change in a
THINK. File:line references are the survey's and are to be re-checked there; nothing here is a fix.

| Syscall | Grows with | Slow part IF-on today? | Lock across it |
|---|---|---|---|
| SYS_WRITE fd 1 (console), sc:7383 | unbounded `len`, 256-B chunks into the polled UART (`drivers/console/serial.rs:264`) and fb console scroll | **No** (`without_interrupts` per chunk, serial.rs:265) | SERIAL, fb CONSOLE spin locks |
| SYS_WRITE file, sc:7861 | ≤ 4 KiB + block I/O | Yes, sc:7879 | — |
| SYS_READ, sc:7554 | ≤ 4 KiB + block I/O | Yes, sc:7598 (user copy IF=0 inside) | — |
| SYS_OPEN, SYS_READDIR, FSYNC, FTRUNCATE, MKDIR_AT, UNLINK_AT, RENAME_AT, STAT_AT | path walk, block I/O | Yes (sc:7485, 7498, 7696, 7986, 7999, 8158, 8178, 8223, 8257) | — |
| SYS_FILE_REPLACE, sc:8015 | ≤ 4 MiB | Partial: user copy IF=0 in 64 KiB chunks with windows; the 4 MiB reserve IF=0; the replace IF-on (sc:8072) | — |
| SYS_MOUNT, sc:7823 → `fs/mod.rs:1793` | volume metadata reads | **No** | NeoFS / mount locks |
| SYS_MAP_REGION / SYS_VM_MAP, sc:8466 / 8511 → `mm/pmap.rs:806/874` | ≤ 16 MiB per call, every page allocated and zeroed up front | **No** | pmap lock, frame allocator |
| SYS_SPAWN (+ variants), sc:2068 → `sched/process.rs:4652` | ELF parse, segment copy/zero, 64 KiB stack, `serial_println` | **No** for the bulk parse and copy (`without_interrupts`, process.rs:4655, inside the shootdown quiesce). But the quiesce/resume pair flips IF directly: a contended TLB-shootdown sender lock waits with IF on and then disables it, and resume enables IF unconditionally (`mm/tlb_shootdown.rs:49,281,285`; Atlas 737). So it isn't all IF=0, and not through the opt-in | cap graph, PROCESSES, quiesce |
| SYS_MODEL_LOAD, sc:3643 | whole model: read, BLAKE3 of every weight, copy into arena tensors | Partial: NeoFS reads IF-on (sc:3726–3756); `Model::from_neom_bytes` (`ai/model.rs:95`, `:461`, `ai/sharing.rs:87`) and the boot-module path (`boot_modules.rs:345`) IF=0 | arena, dedup registry |
| SYS_INFER_RUN, sc:4108/4222 | ops × tensor size | Partial: each CPU op IF-on (`drivers/accel/accel_cpu.rs:134`); glue IF=0 | — |
| SYS_GENERATE (+ variants), sc:4987/5146/5430 | tokens × forward pass | Yes on the inference stack (real-lm); partial otherwise | yielding stack lock |
| SYS_TENSOR_CREATE / TENSOR_WRITE, sc:3049 / 3245 | 64 MiB (256 MiB real-lm), copied twice | **No** | arena |
| SYS_FB_PRESENT, sc:9831 → `atrium/buffer.rs:408` | damage rows × width | **No** on main (the FB step-1 branch makes the blit row copies, and gates them) | FB spin lock (shared with the console) |
| SYS_GPU_COMPUTE_SUBMIT_BLUR, sc:9890 | 2-pass blur ≤ 64 MiB + a 64 MiB allocation | **No** | — |
| SYS_BUFFER_CREATE, sc:9622 → buffer.rs:146 | zeroes ≤ 64 MiB | **No** | — |
| SYS_SEND / TRY_SEND / RECV, sc:6912 / 6990 / 6952 | unbounded `cross_pmap_copy` | **No** (`without_interrupts`, sc:6927) | channel lock |
| SYS_PIPE_WRITE, sc:2772 | unbounded `len`, chunked | **No** between parks | pipe lock |
| SYS_SOCKET_* , NET_DIAL/RESOLVE/ENABLE_TLS, GETRANDOM | ≤ 2 KiB / ≤ 64 KiB | No, short | — |
| SYS_INSTALL_RUN, sc:10503 → `installer_ui.rs:151` | BLAKE3 of the whole bundle (`installer.rs:135`), per-file BLAKE3, full-disk writes and read-back | **No**, except the block I/O waits; the comments at installer.rs:30 and installer_ui.rs:17 say "interrupts on", but nothing turns them on | block claim, installer |

The sign-in KDF (Argon2id, m = 64 MiB) runs in ring 3 (`userland/vault-core/src/lib.rs:92`), so it is IF=1; its
kernel cost is the 64 MiB arena through SYS_MAP_REGION (four 16 MiB zero-fills, IF=0).

**Ranked by how long they can run IF=0:** INSTALL_RUN; MODEL_LOAD's build; SYS_WRITE to the console on real
hardware (≈87 µs a byte at 115200 baud, unbounded); MOUNT; TENSOR_CREATE/WRITE; BLUR and BUFFER_CREATE; SPAWN;
SEND and PIPE_WRITE; FB_PRESENT (per frame); MAP_REGION; INFER_RUN glue.

**For the login boot tests** (the stalls of 2026-12-07), the candidates by what that scenario does: MODEL_LOAD
(Arthur loads its vocab and model), MAP_REGION (the KDF arena at sign-in and at each unlock), SPAWN (Arthur and the
helpers), console writes (every log line), FB_PRESENT (every frame). The IF=0 measurement
(`THINK-2026-12-07-irq-off-measure.md`) names which one, with the syscall number.

**Also found:** INSTALL_RUN's comments (`installer.rs:30`, `installer_ui.rs:17`) say the install runs with
interrupts on, but nothing turns them on. That's a comment defect to fix on its own, later.
