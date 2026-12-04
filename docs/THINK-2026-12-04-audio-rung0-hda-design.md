<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# OT-126 audio rung 0 — HDA design THINK (relay 448, Jarvis)

> **PM note, 2026-12-04 (J.c.'s decision):** §2.1's "refuse physical DMA" for a machine with **no IOMMU at all** is
> superseded. J.c. approved audio there under the fenced arena alone, with a plain notice in the boot log and in
> Settings. A machine that has an IOMMU still requires proven remapping, and an IOMMU we can't drive still refuses.
> The rule is in `CLAUDE.md` (the I-14 section). The rest of this design stands.

Build classic HDA playback behind a default-off feature, with separate revocable playback/capture authority, copied S16LE PCM, and every device-visible allocation fenced before programming. Rung 1 proves the complete process-to-QEMU-to-WAV path, including channel identity and cancellation, under emulated VT-d; it does not prove physical sound. Physical DMA defaults to refusal unless the controller's requester is demonstrably remapped to the arena. The Lenovo evidence reports no DMAR, IVRS, or IOMMU function, so its rung 2 execution is blocked under that policy, although its codec route can be designed now. **Question for J.c.: should physical HDA refuse DMA without a proven IOMMU, or permit fenced-arena-only operation on the Lenovo? Recommendation: refuse; an arena-only exception would explicitly relax I-14(c2) and needs its own decision and gate before execution.**

## 0. Scope, evidence and conventions

Design only: no driver, syscall implementation, vendor binary, or build configuration changes. Baseline `00bd01acacadc44eb399ca0c45bde2e03518b675` (`origin/main` after the dispatch fetch). This is the RETURN requested by `Plans/DISPATCH-2026-12-04-relay-448-audio-rung0-design.md`, following the banked voice findings, especially §§1, 5, 6 and 8. All gates below are proposed acceptance requirements, not results claimed by this relay.

Read the required CLAUDE.md containment, trap-mining, blind-hardware, byte-oracle and complexity rules; the invariant ledger; `dma_arena.rs`; the three files under `drivers/iommu/`; and AHCI end-to-end, with xHCI's fence and ISR paths as the closer containment example. Follow their thin volatile-MMIO glue, pure `*_logic.rs` policy/layout tier, atomic discriminator snapshots, bounded waits, and process/IRQ lock separation. AHCI is legacy identity-domain substrate: its early bus-master enable and unrestricted allocations are **not** the audio containment template.

The required `curl --max-time 5 http://127.0.0.1:8404/health` returned connection refused. Used direct reads and exact-symbol searches; left the PL-managed RAG unchanged. Raw upstream sources were fetched with `curl` into temporary storage, not vendored. The HDA PDF was downloaded and its literal tables read locally. The earlier raw Lenovo ALSA attachment timed out on this relay's re-fetch; route node numbers below are explicitly inherited observations from the banked findings and their recorded raw-source hash, pending the actual machine's graph readback. No new board-specific node number is inferred from Linux.

References [S], [B], [O], [L], [Q] and [H] are pinned or retrieval-hashed in §8. Exact protocol encodings come from [S] and permissive BSD sources, with [H] supplying the observed board route. Linux is a behavior/trap reference only. QEMU source is used to understand the independent emulator/oracle, not as driver code to port.

## 1. Device model and bring-up

### 1.1 Controller, command transport and discovery

Bind a supported PCI HDA function (class/subclass/prog-if `04:03:00`) and its BAR0, not the first multimedia function. The Lenovo analog candidate is AMD FCH Azalia `1022:780d`, observed at `00:14.2`; AMD HDMI is a separate function. Neither Intel branding nor HDMI codec discovery proves an internal speaker route. Read GCAP for address width and input/output/bidirectional stream counts; reject an inconsistent total above the 30 stream interrupt slots and validate BAR length against the greatest used descriptor offset. Initially support one controller, one playback stream, one analog route, no DSP/SOF, suspend/resume, mixing, or capture activation. Enumerate capture topology without powering an input route or starting an input stream. [S §§3–4; B]

Sequence, with every wait bounded and every failure returning a named stage:

1. With `audio-hda` enabled, disable the selected function's bus mastering before touching DMA setup; enable only PCI memory decoding to map MMIO. Mask HDA interrupts, clear RUN on every implemented stream, stop CORB/RIRB, and disable the position-buffer engine. Do not call the combined memory-and-bus-master helper at entry. Establish the arena and the requester-domain proof in §2 before any DMA engine or bus mastering is enabled.
2. Clear `GCTL.CRST`, read back zero, hold reset at least **100 microseconds**, set CRST, read back one, then wait at least **521 microseconds** before trusting codec presence. Use a conservative 1 ms codec-discovery delay, as FreeBSD does. Do not measure this delay with WALCLK while the link is in reset. Use the existing calibrated kernel timer. A 100 ms overall controller-reset deadline and a 10 ms stream-reset deadline are initial software limits, not spec timing constants. [S §4.2–4.3; B `hdac_reset`]
3. Snapshot `STATESTS`, then acknowledge only its observed codec-presence bits (RW1C). Probe each present codec address, not just address zero. Read vendor/revision/subsystem identity, root subordinate-node range, and function-group types; choose an audio function group. Bound enumeration to legal node addresses and a fixed edge budget; refuse malformed ranges, cyclic traversal, unsupported connection encodings or exhausted budgets.
4. Use **CORB/RIRB in rung 1**, with one solicited verb outstanding globally. Choose the largest advertised size (256, 16, or 2 entries); never invent support when capability bits are absent. CORB entries are 4-byte commands, RIRB entries are 8-byte response/extension pairs. Allocate separate zeroed, 128-byte-aligned fenced spans; stop engines before base/size changes. Reset CORBRP using its reset-bit handshake, zero CORBWP, reset RIRBWP, set the software response consumer to zero, acknowledge old status and set RINTCNT=1. Start the RIRB receiver before the CORB sender. First command occupies CORB slot **1**, not slot 0. Publish bytes with release ordering before advancing CORBWP; acquire before consuming a returned entry. Match codec address and solicited/unsolicited flag, never treat an unsolicited event as the pending reply. A 100 ms per-verb deadline, one controller recovery attempt, then quarantine bounds failure. Overflow, unexpected response or timeout invalidates the transaction; no silent reuse of its response. [S §4.4; B `hdac_corb_init`, `hdac_rirb_init`, `hdac_send_command`]
5. Immediate commands are an optional **later diagnostic mode**, not the universal transport or an automatic fallback. ICOI/ICII/ICIS are optional, and must never operate concurrently with CORB/RIRB. With both engines stopped, wait ICB=0, clear IRV by writing one, write ICOI, set ICB, await ICB=0 and IRV=1, read ICII, acknowledge IRV. Absent support or timeout fails the mode. Disabling command DMA does not remove PCM DMA's containment requirement. [S §3.4]
6. Build the widget graph: widget type/capabilities, PCM/rate support (including function-group inheritance), connection-list length and short/long entries with range expansion, pin defaults/capabilities, power support and input/output amp capabilities. Resolve an output pin backward to a supported DAC through selectors/mixers; select the **connection index**, not its node number. Record the selected graph and verify readbacks before running a stream. No unrestricted process-supplied verbs or MMIO API.
7. Keep the route muted while configuring. Bring the function group and power-controllable path widgets to D0 and poll actual state; configure selectors, output pin enable and capability-supported EAPD. Program the converter format and nonzero stream tag/channel. Unmute only the selected path's supported amps at a gain derived from their reported step/offset limits; start at attenuation, not maximum. Unmute and audible playback require the playback grant. Capture pins/ADCs stay inactive. [S §7; B `hdaa.c`; O]

### 1.2 Register and verb crib sheet

Offsets are byte offsets from BAR0. Access widths matter: a 32-bit write across the 24-bit stream control register would also write its adjacent RW1C status byte. Use byte accesses for the three control bytes and separate status access. [S §3.3; B `hdac_reg.h`]

| Register group | Offset and width | Relevant operation |
|---|---|---|
| GCAP / GCTL / STATESTS | `0x00` u16 / `0x08` u32 / `0x0e` u16 | GCAP.64OK bit 0; ISS bits 11:8, OSS 15:12, BSS 7:3; GCTL.CRST bit 0 |
| INTCTL / INTSTS | `0x20` / `0x24`, u32 | GIE bit 31, controller bit 30, descriptor bits below; status is a summary, clear leaf causes |
| CORB | base low/high `0x40/44` u32; WP/RP `0x48/4a` u16; CTL/STS/SIZE `0x4c/4d/4e` u8 | RUN=bit 1, RP reset=bit 15; memory-error status bit 0 RW1C |
| RIRB | base low/high `0x50/54` u32; WP/count `0x58/5a` u16; CTL/STS/SIZE `0x5c/5d/5e` u8 | DMA enable=bit 1; response/overrun status bits 0/2 RW1C |
| Immediate | ICOI `0x60` u32, ICII `0x64` u32, ICIS `0x68` u16 | ICB bit 0; IRV bit 1 RW1C |
| Position DMA | lower/upper `0x70/74` u32 | lower bit 0 enables; **zero/disabled in rung 1** |
| Descriptor n | `s = 0x80 + 0x20*n` | input descriptors first, then outputs, then bidirectional |
| Stream controls/status | `s+0..2` control bytes; `s+3` status byte | SRST bit 0, RUN 1, IOCE 2, FEIE 3, DEIE 4; tag in control bits 23:20; status BCIS/FIFOE/DESE bits 2/3/4 RW1C |
| Stream data setup | LPIB `s+4` u32, CBL `s+8` u32, LVI `s+0x0c` u16, FMT `s+0x12` u16, BDL low/high `s+0x18/1c` u32 | First output descriptor is **n=ISS**, independent of stream tag |

For 12-bit verbs, command = `(cad<<28)|(nid<<20)|(verb<<8)|payload8`; for 4-bit verbs use `(verb<<16)|payload16` in the low 20 bits. Validate fields before packing. Generic verbs: GetParameter `0xf00`, GetConnectionList `0xf02`, SetConnectionSelect `0x701`, SetPowerState `0x705` (D0=0), SetConverterStreamChannel `0x706`, SetPinControl `0x707` (OUT=0x40, HP=0x80), SetEAPD `0x70c` (enable=0x02 when supported), GetPinDefaults `0xf1c`; SetConverterFormat is **4-bit `0x2`**, SetAmpGainMute **4-bit `0x3`**. GetParameter payloads include vendor `0x00`, subordinate nodes `0x04`, function type `0x05`, widget caps `0x09`, PCM sizes/rates `0x0a`, stream formats `0x0b`, pin caps `0x0c`, connection-list length `0x0e`. Do not put a 16-bit format into an 8-bit-verb builder. [S §7.3; B `hda_reg.h`]

Independent hand-laid command oracles (codec 0; illustrative discovered nodes, not a universal route):

```text
root GetParameter(vendor):          word 000f0000 -> CORB bytes 00 00 0f 00
DAC 0x11 SetFormat(48k/S16/stereo): word 01120011 -> CORB bytes 11 00 12 01
DAC 0x11 SetStream(tag=1,ch=0):     word 01170610 -> CORB bytes 10 06 17 01
```

FMT=`0x0011`: PCM, 48 kHz base, multiply/divide by one, 16-bit sample code 1, channels-minus-one=1. Assert literal `11 00` against both controller-format and converter-command builders. A solicited RIRB vendor response `0x14f1510f` from codec 0 has bytes `0f 51 f1 14 00 00 00 00`; changing extension byte 4 to `10` marks unsolicited and must **not** satisfy that request. [S §§3.6–3.7; B]

### 1.3 Stream descriptors and BDL

Stream tag 1 is a link identifier, not a descriptor index. Rung 1 uses the first output descriptor; input descriptors remain stopped even though `hda-duplex` exposes one. Before reprogramming: RUN=0 and readback, SRST=1 and readback, SRST=0 and readback; then program CBL/LVI/BDL/FMT/tag, acknowledge leaf status, enable just this stream's interrupts, release-publish PCM/descriptors, and set RUN. Never change CBL or the BDL while RUN=1. [S §§3.3.35–43, 4.5; B `hdac_stream_*`]

The BDL has 2–256 entries at a 128-byte-aligned base. Each 16-byte LE entry is address:u64, length:u32, IOC/reserved:u32 (only bit 0 allowed). PCM buffer starts are 128-byte aligned; lengths are nonzero even numbers and whole PCM frames. Rung 1 uses four separately fenced periods, each 480 stereo S16 frames = 1,920 bytes = 10 ms; LVI=3, CBL=7,680 bytes, IOC=1 on each entry. Descriptor lengths cover only samples, not allocator padding. Check the complete address interval and overflow, not just the first byte; all four periods and the complete BDL require witnesses. With GCAP.64OK clear, every programmed interval must end below 4 GiB; arena allocation above that limit fails locally rather than truncating a pointer. [S §3.6; B]

Hand-laid BDLE oracle for a **hypothetical already-fenced** period at `0x00123000` (it does not authorize that physical address):

```text
offset 00: 00 30 12 00 00 00 00 00   address 0x00123000
offset 08: 80 07 00 00               length 1920
offset 0c: 01 00 00 00               IOC=1, reserved=0
CBL bytes: 00 1e 00 00; LVI bytes: 03 00
```

LPIB and BCIS are progress hints, not ownership bits. BCIS can precede audible delivery because it marks DMA fetch into the FIFO; one interrupt can cover several completed periods. Reconcile progress modulo CBL with a monotonic software frame count and elapsed-time bounds. CBL at the wrap boundary is handled explicitly. Do not infer “one IRQ = one period,” or infer exact DAC position from a DMA position. Position-buffer DMA stays off; enabling it later requires a fenced 128-byte-aligned allocation with 8-byte slots for **all** descriptors. [S §§3.3.36–37, 3.6.1; B; L]

For cyclic refill, only the service writes released periods, and only before their next fetch deadline; descriptors remain immutable. Maintain two ready periods ahead and a 5 ms service/watchdog cadence. When data is exhausted, zero a safely owned future period and stop/mute before the next unavailable period; require an explicit new start after underrun. If progress is ambiguous, more than one lap could have elapsed, or the refill deadline is missed, stop/reset instead of guessing which period is safe to overwrite. A scheduler failure can still cause hardware to replay a cyclic buffer before recovery: HDA has no per-period ownership bit. The underflow/stall gates must detect that failure, not claim the arena prevents it. This first interface bounds queue-ahead to 40 ms; it does not promise gapless audio under arbitrary CPU starvation.

### 1.4 Generic HDA versus the Lenovo route

Reset, rings, descriptor format, discovery, graph traversal and standard power/amp/pin verbs are generic HDA. Controller-specific PCI quirks and board-selected routes are separate data, never a vendor-wide unconditional verb script.

The banked raw probe identifies Conexant **CX20751/2 `0x14f1510f`**: speaker pin `0x17` connected to DAC `0x11`; headphone pin `0x16`; analog internal microphone pin `0x1a` selectable by ADC `0x13` (also reachable from `0x14`); external microphone pin `0x19`. Rung 2 first matches controller, codec/subsystem identity and the actual graph. If the owner's graph differs, dump bounded content-free topology and refuse the canned route. No default assumption of Realtek, no mandatory firmware blob, and no claim that this classic HDA path handles ASUS SOF/SoundWire. [H; banked findings §1]

Conexant EAPD policy, pin-amp workarounds, synchronized command completion and combo-jack mode changes are prior-art traps, not permission to copy Linux's private verbs. The documented CX20751/2 headset-mode behavior includes vendor-specific merged-mic switching; this belongs to the later capture/jack design. G50-30/G50-80 digital-mic quirks and newer SN6140 resume delays are **not** evidence for this G50-45 analog mic. Rung 2 starts with standard speaker/headphone controls and capability readback; any private-verb requirement triggers a new permissive/spec source and its own matched fixture before use. [L]

## 2. I-14 containment decision

### 2.1 Address boundary and platform policy

**Every DMA allocation goes through `dma_arena::fence(physical_addr, len)`**: BDL, CORB, RIRB, every PCM period, and any later position buffer. Allocate with `DmaBuffer::alloc_in_arena`; hold owning allocations through quiescence. Every audio base/descriptor writer accepts `FencedDmaAddr`, checks alignment/address width, and accepts no process physical address. `fence` proves arena bounds, not allocation ownership or initialization; the driver must also retain the correct live span and forbid overlap with another active object. An unset/exhausted arena refuses audio. Use zeroed storage and release/acquire ordering; volatile access alone is not DMA publication.

Current VT-d maps the whole shared connectivity arena, not individual audio spans. Reuse that arena-only domain for HDA; it excludes governance/tensor/ordinary process memory but does **not** isolate audio from other DMA allocations in that arena. A later per-device arena would be a separate design. PCI `iommu_class` currently classifies HDA as **Substrate**, leaving it in DID_IDENTITY. Under `audio-hda` only, classify the supported HDA function as Connectivity for DMA-domain purposes and explicitly fence its requester before bus-master enable. Unknown multimedia, HDMI functions not being driven, and SOF/DSP paths are not swept into a new driver by class alone.

| Platform | Actual containment and required behavior |
|---|---|
| QEMU without `intel-iommu` | Arena checks provide c1 only; **refuse DMA**, exercise the negative gate. No implicit emulator exemption. |
| Rung 1 QEMU q35 with emulated Intel VT-d | Both c1 and c2 only after HDA requester context maps the arena, translation and invalidations complete, and the fault gate observes this requester's out-of-arena DMA being blocked. TCG requires no host VT-d. |
| Lenovo 80E3, currently evidenced | Seat K §1.7 reports no DMAR, no IVRS in 213 logs and no IOMMU PCI function. **No c2; refuse physical DMA.** Safe PCI identity inventory can report the reason; do not start CORB/RIRB or PCM just to inspect codecs under the default policy. |
| Lenovo if a future probe exposes AMD-Vi/IVRS | Still refuse: our driver is Intel VT-d only. Firmware exposure is not an AMD remapping implementation. Require a separately reviewed AMD domain/invalidations/fault gate first, or J.c.'s explicitly recorded relaxation. |
| Intel physical machine | Conditional, not automatic: `vtd` built and enabled, responsible DRHD covers this requester/segment, supported address width/coherency, no identity alias or required out-of-arena RMRR for it, successful narrow+invalidation, then bus master. Missing proof refuses this audio device while the OS continues. |

**Pre-build dependency:** existing `iommu::enabled()` means *any* unit has TES set, not that this requester's unit does. `fence_source_id()` returns a bool after invalidation helpers whose timeout is not propagated. Neither alone is an admission proof. Rung 1A must supply an audio admission result that verifies responsible-unit TES, the exact context/domain, cache/IOTLB completion and address-width support. Initially support a checked segment-0, single INCLUDE_PCI_ALL DRHD topology (QEMU) and refuse ambiguous/multiple-unit topologies rather than invent scope coverage. `acpi/dmar.rs` caches bases and include-all flags but not all segment/device-scope information; retain/validate the needed topology in the feature-enabled path. Physical Intel expansion needs proper scope/alias/RMRR accounting. Failure leaves HDA bus mastering off. Preserve existing feature-off VT-d behavior and require its prior regression family green.

The recommendation is **refusal**, not fenced-arena-only execution. Software fencing catches our own descriptor errors (c1), but cannot stop a device inventing an address (c2). No AMD-Vi implementation is silently added to a playback PR. J.c.'s question at the top is the single policy decision: until answered and banked otherwise, rung 2's physical run is blocked; design and QEMU work can proceed.

### 2.2 The three explicit I-14 answers

**(a) Lock isolation.** ISR reads an atomically published immutable MMIO/stream snapshot, acknowledges leaf status, records bounded atomic counters/pending bits and returns through the existing IRQ wrapper/EOI path. It takes no process-side controller lock and no AI `INFLIGHT`, `RECENCY`, tensor `ARENA`, reservation or `TABLE` lock; no cap-graph lookup, user copy, allocation, codec wait or logging in IRQ context. Service context resolves pending work. Source reachability checks and the runtime no-AI-lock-in-IRQ assertion are mandatory. Never stop hardware while holding `CAP_GRAPH`; detach authority/work first, then perform bounded device teardown outside that lock.

**(b) Liveness under interrupt storm.** A bounded handler alone does not bound repeated interrupt entry. One pass visits at most 30 descriptor summaries and records at most 32 pending events; command responses are drained by the service with a 32-entry pass budget. The first ISR in a 5 ms service interval masks this controller's local interrupt enables, acknowledges observed leaf sources and posts pending work. Subsequent entries do not replenish the budget. The service polls progress on its fixed cadence and re-enables local sources only after drain; repeated asserted/no-progress status for three service passes quarantines audio. For shared INTx, mask HDA locally, never disable unrelated users' line. IRQ routing/EOI integration must leave the timer live. A storm can lose sound, not consume unbounded work or queues. Under forced residency-daemon starvation, the existing P4b synchronous direct-reclaim backstop must still produce the same tensor bytes and accounting. Gate both actual IRQ delivery and the bounded-handler seam; a synthetic loop alone does not prove the CPU can escape an IRQ storm.

**(c) Memory isolation.** Witness-only programming provides c1; proven requester translation to the arena provides c2. On every unsupported/no-IOMMU path, leave bus mastering and DMA engines disabled. On timeout/revoke, never release a device-reachable span merely because a software handle disappeared. Stop/reset the stream; for controller failure stop command rings, mask interrupts and clear bus mastering, retaining mappings and reachable storage in quarantine until quiescence is established. Do not restore an identity domain or disable VT-d while HDA can still DMA. A dying audio driver may consume its fixed reserved arena budget; it cannot allocate indefinitely or return active DMA memory to general allocation.

## 3. Capability and process PCM interface

### 3.1 Authority and lifetime

Add distinct handle kinds `AudioPlaybackCap`, `AudioCaptureCap`, and direction-scoped `AudioStream`, integrated with existing `CapId`/`CapRights`, derive/grant/inherit/revoke graph and stale-handle checks. Playback never confers capture. Trusted bootstrap policy mints a root only for an approved endpoint; no ambient “open default sound card” path. Scope includes the endpoint and immutable limits on formats/channels/rate, period storage, concurrent streams and lifetime/purpose. Child scope and meta rights can only shrink. A stream remains a descendant of its authorizing cap; transferring the stream preserves that ancestry. Closing the last stream handle stops it; revoking an ancestor stops all affected descendants even when another process holds them.

Use existing meta bits USE/DERIVE/GRANT/REVOKE. Proposed per-kind semantic bits: playback SUBMIT=`0x01`, CONTROL=`0x02`, QUERY=`0x04`; capture READ=`0x01`, CONTROL=`0x02`, QUERY=`0x04`. Direction is a handle-kind check in addition to rights, never just the identical bit value. Stream rights attenuate from the source. Do not grant delegated CONTROL the power to reset another tenant's controller. First implementation permits one active playback stream; conflicting open is EBUSY. Capture cap representation is reserved in rung 1 but no capture grant is minted and capture open returns ENOTSUP. Rung 3 adds the trusted live indicator and owner-purpose/lifetime policy **before** capture can start. Endpoint unplug/removal invalidates its generation; identities cannot silently retarget an existing grant.

Use process memory as the PCM boundary; no userspace DMA mapping, MMIO, BDL or raw verb handles. Playback write copies into bounded kernel staging, validates the entire range with checked frame-to-byte multiplication, and publishes copied samples only after checking stream generation/authority again under its serialization boundary. TOCTOU of sample contents changes only that caller's copied audio, never descriptors. Capture later copies only completed private periods into the caller's checked writable memory. A playback-only holder cannot read loopback or capture. Discontinuity/overflow is visible through queries. Charge staging/objects/frames to the existing account mechanisms where enabled; do not make audio a hole in I-18. Total audio DMA reservation is bounded (initially at most 16 pages/controller, one controller), with no allocation in ISR or unbounded allocation on recovery.

### 3.2 Proposed syscall contract and independent bytes

Names below specify the proposed ABI; numeric syscall IDs must be allocated and collision-checked against fresh main in rung 1B, not guessed into this design. Use the current x86-64 syscall calling convention (`RAX` number; `RDI, RSI, RDX, R10, R8, R9` arguments; signed result in RAX). All unused arguments must be zero. Unknown IDs retain today's ENOSYS behavior with the feature off.

| Operation | Arguments and result |
|---|---|
| `audio_open` | `(cap, config_ptr, 32)` -> derived stream handle; validates cap kind, scope, length/version and reserved fields; creates a stopped stream |
| `audio_write` | `(playback_stream, pcm_ptr, frames)` -> whole frames copied, at most one configured period per call; nonblocking partial result only at whole-frame boundaries; full queue EAGAIN |
| `audio_read` | `(capture_stream, pcm_ptr, frames)` -> whole frames copied later; same shape, ENOTSUP in rung 1; wrong direction EPERM |
| `audio_control` | `(stream, action)` -> 0; START=1 requires two queued periods, STOP=2 discards queued data and quiesces; no user controller-reset verb |
| `audio_query` | `(stream, selector)` -> nonnegative scalar; STATE=0, completed-frame count=1, underruns=2, overruns=3, discontinuity sequence=4; unknown selector EINVAL |

Queries use saturating counters below the signed-result limit. States: STOPPED=0, RUNNING=1, XRUN=2, FAILED=3. After revocation the handle fails EBADF; failure is observable by an unaffected trusted control endpoint's diagnostics, not by preserving revoked query authority. Closing uses existing handle close; grant/revoke use existing syscalls. Zero frame count returns zero after authority/direction validation and does not dereference PCM. Unsupported config is ENOTSUP; malformed fields EINVAL; invalid user span EFAULT; allocation/budget failure ENOMEM; no isolated device ENODEV. Failed writes publish no frames from the failing call. No blocking ABI/wait struct is introduced in rung 1; nonblocking polling keeps park/revoke integration out of the initial path. Later wait support must use the existing token protocol, not invent another one.

`AudioConfigV1`: exactly 32 bytes, little endian, no native padding or pointers:

| Offset | Type | Meaning |
|---|---|---|
| 0 / 2 | u16 / u16 | version=1 / size=32 |
| 4 / 5 / 6 / 7 | u8 each | direction (0 playback, 1 capture) / format (1=S16LE) / channels / reserved=0 |
| 8 | u32 | sample_rate_hz |
| 12 | u32 | period_frames |
| 16 | u32 | period_count |
| 20 | u32 | flags=0 |
| 24 | u64 | reserved=0 |

Rung 1 supports only 48,000 Hz, stereo, S16LE, 480 frames/period and four periods. Additional supported formats can be negotiated through later endpoint enumeration; the same structure already expresses mono capture without repurposing playback fields. It is not silently resampled in the kernel.

Hand-laid 48 kHz stereo playback config (not writer-generated):

```text
00: 01 00 20 00 00 01 02 00
08: 80 bb 00 00 e0 01 00 00
10: 04 00 00 00 00 00 00 00
18: 00 00 00 00 00 00 00 00
```

To describe future mono capture, only byte 4 becomes `01` and byte 6 becomes `01`; period byte count becomes `480*1*2=960` in the implementation, not in a hidden ABI field. Opening that valid capture request is still ENOTSUP until rung 3. PCM is interleaved `[L0,R0,L1,R1,...]`; four illustrative stereo frames `(0,0),(4096,-4096),(-32768,32767),(1,-1)` have exactly:

```text
00 00 00 00  00 10 00 f0  00 80 ff 7f  01 00 ff ff
```

Rung 1B must assert these literal config/PCM/command/BDLE examples independently of encoder/decoder round trips. Negative fixtures include swapped endian, version/size mismatch, reserved bytes set, unsupported channel/rate, zero/overflowed geometry, bad user range, excessive frame count, wrong-direction kind and rights attenuation. These are design fixtures, not executable code delivered by this relay.

### 3.3 Revocation in flight

Linearize revoke in the existing cap graph: reject new opens/submissions immediately, advance the stream generation and detach descendants/work. Do hardware operations after dropping the graph lock. A writer that began copying earlier must revalidate and lose to revoke before publication; stale completion generations are discarded. Stop/mute the affected converter, clear RUN and wait, perform stream reset, and cancel queued copied PCM. Wake/cancel any future waiters with the existing protocol. STOP follows the same device-quiescence path but preserves stream authority for a new start; revoke does not.

Use a 100 ms total teardown budget. Successful teardown clears private PCM/staging after quiescence and releases spans; failed teardown masks the device, clears bus mastering, quarantines its still-reachable spans and returns a named failure rather than freeing them. Repeated timeout cannot allocate another controller's worth of spans. A controller-wide recovery fails any other streams explicitly; no hidden reset of unrelated tenants. Existing OT-99/OT-104 abandoned-wait issues must not be papered over with a dropping-Arc assumption.

Already-fetched FIFO/host-backend samples cannot be recalled. The guarantee is immediate authority revocation plus bounded stop and no new publication, with an explicitly tested residual-audio bound (40 ms queued PCM plus a measured, pinned emulator tail, initially capped at 100 ms total). It is not “instant physical silence.” Future capture revoke stops ADC delivery before the trusted indicator turns off and zeroes private capture storage; playback revoke cannot revoke independent capture authority or vice versa.

## 4. Rung 1 gate: independent captured-file proof

### 4.1 Hermetic launch and fixture

Extend xtask rather than a manual host-audio setup. Pin the runner image/QEMU binary digest, machine version, firmware/ISO and fixture hashes in CI. The reviewed emulator source is [Q]; the build must record the actual runner binary version/digest and verify these options against it. No QEMU executable is installed in this worker, so this relay does not claim a successful launch. A different unsupported binary is an infrastructure failure, never a skipped green cell.

Required audio/IOMMU arguments, added to the existing boot/disk/debug-exit harness (IOMMU before the devices it protects):

```text
-machine q35 -accel tcg,thread=single -cpu qemu64 -smp 1 -m 512M
-icount shift=0,align=off,sleep=off
-rtc base=2026-01-01T00:00:00,clock=vm
-display none -monitor none -net none
-device intel-iommu,intremap=off,caching-mode=on
-audiodev wav,id=audio0,path=audio-rung1.wav,timer-period=1000,out.fixed-settings=on,out.frequency=48000,out.channels=2,out.format=s16
-device intel-hda,id=hda0
-device hda-duplex,bus=hda0.0,audiodev=audio0
```

The required pair is `-device intel-hda -device hda-duplex`; IDs/bus/backend above make its wiring explicit. Preserve the existing serial capture and debug-exit mechanism without conflicting `-nographic`/monitor arguments. Work in a clean per-cell directory; no shared WAV path. Unset inherited QEMU audio settings, never auto-select ALSA/PulseAudio/PipeWire or a physical speaker/mic. WAV backend has one output voice and **zero input voices**: it records playback and cannot serve as a rung 3 capture fixture. [Q; official QEMU invocation documentation]

Use virtual-clock deadlines, fixed instruction counting, deterministic guest fixtures and no host sleeps to choose tone boundaries. QEMU's HDA timers and WAV rate controller use `QEMU_CLOCK_VIRTUAL` in the reviewed source. Host timeout (initially 180 seconds) is only a hang watchdog; tone rate/duration never comes from host elapsed time. Close QEMU normally via the harness so WAV RIFF/data lengths are finalized; a timeout, kill, zero/unfinalized data length or truncated file fails. Rerun the same fixed fixture on every runner class, including one loaded-host run, and require identical verdicts; archive launch/version/fixture/WAV hashes and oracle output. Do not depend on KVM or host CPU instructions. The main deterministic oracle is single-vCPU; an additional NEO_SMP=4 storm/cap-race scenario uses the repo's established SMP harness and the same byte/accounting expectations.

The unprivileged fixture process receives only playback authority and feeds a committed, independently reviewed integer PCM asset through the public syscalls. It emits a 2.000 s program at 48 kHz: **0.5 s left-only 1,000 Hz**, **0.5 s right-only 1,500 Hz**, **0.5 s both with those distinct respective tones**, **0.5 s digital silence**, then STOP. Peak amplitude 4,096 sample units, with fixed 5 ms onset/offset ramps per active segment. For this emulator-only measurement, set supported codec amps to their decoded **0 dB** step and pin backend gain at unity; the low digital amplitude supplies attenuation without changing the RMS oracle. Physical playback starts with additional conservative attenuation and has a separate listening gate. Exact phase/sample bytes and SHA-256 are committed with the fixture; runtime transcendental math is unnecessary. Use the existing neo-test deterministic boot/seed inputs and pin all required assets offline; no host entropy, model download or wall-clock value selects the tone. Total submitted program is 96,000 stereo frames, 384,000 bytes. Queuing timing and final silence are part of the asset schedule; a kernel-generated tone bypassing the process/cap/copy seam is insufficient.

### 4.2 Oracle and thresholds (fixed before implementation tuning)

Run a host oracle independent of the driver, guest tone asset loader and any guest logs. Parse the captured RIFF chunks with checked lengths/padding; require PCM, LE S16, stereo, **48,000 Hz**, block align 4, byte rate 192,000. Locate the first active signal using a fixed 10 ms window RMS threshold of 128 sample units; allow at most 250 ms leading silence. Do not search indefinitely or crop each segment independently to conceal gaps.

Relative to that one onset, require the 0.5/1.0/1.5 s transitions within **20 ms**, active program duration 1.500 s ±20 ms, and captured silence through the 2.000 s endpoint. Ignore only the first/last 20 ms of each active segment for frequency/RMS windows. Require active-channel RMS **2,750–2,950** (full-scale units; expected un-ramped sine `4096/sqrt(2) ≈ 2896.3`), inactive-channel RMS **≤2**, and silence RMS ≤2. For each active channel/window, an independently computed spectrum must peak within **5 Hz** of its assigned frequency, with at least **95%** of non-DC spectral energy in the ±10 Hz band. Require no sample magnitude >4,100 and no interior 10 ms active window below RMS 2,600. These checks distinguish pitch/rate errors, clipping, gaps, mono duplication, channel swap, unwanted mixing and a silent boot marker.

Require at least the programmed 0.5 s final silence (20 ms boundary tolerance) and stop observation before successful exit; permit no more than 100 ms additional pinned backend tail. Thus the onset-to-file-end interval must be **1.980–2.100 s**, with everything after the active 1.5 s interval silent. Whole-file length equals leading pad plus that interval and must agree with RIFF/data sizes; no arbitrary file truncation to pass duration. If QEMU's measured buffering cannot meet these predeclared bounds, the gate is red and the design must be revised with evidence, not silently loosened per runner. A frame counter printed by the driver is supplementary evidence only.

Prove the oracle itself with fixed WAVs: valid reference accepted; silence, 44.1 kHz/mislabeled data, wrong pitch, half duration, swapped channels, dual mono, gap, clipping and truncation each rejected. The oracle's parser also has a hand-laid minimal RIFF example in its eventual PR, per I-12. Do not produce expected WAVs with the driver under test.

### 4.3 Required companion cells

| Cell | Required observation |
|---|---|
| Playback grant/attenuation | No cap, wrong kind, missing rights, expired/revoked ancestor and stale reused handle refuse; correctly granted descendant produces the WAV program. Grant/derive cannot widen scope or direction. |
| No IOMMU / failed admission | Omit `intel-iommu`, or inject responsible-unit/invalidation failure: named refusal, bus mastering off, no CORB/RIRB/stream start; OS still reaches its normal gate. |
| DMA fault proof | Under vIOMMU, normal fenced path works; private test-only negative control targets an independently reserved out-of-arena sacrificial canary via this HDA requester. Require SID+address fault and unchanged canary for an attempted RIRB write; test an out-of-arena read through a PCM/BDL path too. No live tensor/governance page is a target. Raw override is unreachable in production and cannot create `FencedDmaAddr`. Retain existing `vtd_fence` regression. |
| Underflow | Deterministically withhold producer data after 0.5 s (ordinary queue starvation, not assumed FIFOE injection). Enter XRUN, counter/discontinuity advance, no stale tone replay, silence and bounded stop; explicit restart plays a distinct new fixture. Also inject FIFOE and missed-service/lap ambiguity through the test seam and require bounded failure, no unsafe period overwrite. |
| STOP/reset/restart | Stop mid-tone; captured output ceases within 100 ms and remains silent for at least 250 ms. Start a different-frequency program after successful reset; no prior-generation audio resumes. Repeat across BDL and progress wrap. |
| Revoke/exit/kill | Revoke a parent while a child writes; separate process retains no usable descendant. Same residual bound and no stale publication for revoke, process exit and kill. With stuck RUN/reset injected, quarantine span balance is exact and no further controller allocation occurs. |
| IRQ/storm/governance | Leaf RW1C clearing and real IRQ masking keep timers/service runnable; injected asserted status and queue saturation cannot spin indefinitely. Force residency daemon starvation, observe direct reclaim, byte-identical tensor output and balanced governance accounting at NEO_SMP=4. |
| Feature off | Same baseline feature sets without `audio-hda`: identical loadable kernel bytes and existing gate results, no HDA probe/allocation/IRQ registration/grant. Attached HDA cannot cause an audio path. Details in §6. |

## 5. Prior-art trap bank and capture-before-run

Expose one bounded snapshot per stage/failure, plus atomic counters; no raw PCM in logs. Record controller/codec/subsystem IDs, stage and deadline, chosen graph, command/ring pointers, descriptor/tag/FMT/CBL/LVI, leaf status, LPIB, submitted/completed frames, XRUNs, masked-source count, generation, requester/domain/TES/invalidation result and live/quarantined DMA pages. Emit from process context, not ISR. Sources and discriminators stay armed after the gate.

| Trap / prior art | Failure discriminator and guard |
|---|---|
| Controller reset/discovery delay [S §4.3; B `hdac_reset`] | Log CRST transitions and elapsed delay, STATESTS before/after ack. CRST stuck differs from no codec after the mandated delay. Bound both waits. |
| CORB/RIRB pointer reset, first slot, ring overflow [S §4.4; B] | Snapshot size capabilities, RP/WP, software RP, solicited codec address, overflow status and pending verb. Known vendor request must work through wrap; unsolicited response fixture must not complete it. |
| Power state and amp mute/EAPD [B `hdaa.c`; L] | DMA and captured PCM progress with physical silence is a route failure candidate. Read actual/requested D-state, selected input index, pin control, amp gain/mute and supported EAPD separately; “verb succeeded” is not an audible oracle. |
| Stream reset ordering/format-tag mismatch [S §3.3; B `hdac_stream_*`] | Snapshot RUN/SRST acknowledgements, descriptor n versus link tag, controller FMT and converter readback. A stopped/reset timeout differs from running with wrong format/tag. Refuse start before all readbacks. |
| Position report quirks/early BCIS [B position-buffer option; L HDA notes] | Compare LPIB, elapsed frames, BCIS and monotonic completed count; log reason for wrap ambiguity. DMA position is not DAC position. No position DMA in rung 1; a later quirk is identity-matched with a positive/negative fixture. |
| Interrupt summary versus leaf RW1C [S §3.5; O/B] | Record INTSTS plus SDSTS/CORBSTS/RIRBSTS before/after leaf ack. Persistent leaf differs from cleared leaf but wrong routing/EOI. Never clear INTSTS as if it were the leaf, never write status with a broad control-register store. |
| MSI/legacy routing differences [B MSI quirk; L HDA notes] | Snapshot configured vector/route, real IRQ count, poll progress and mask transitions. Polling progress with zero IRQs localizes routing; repeated IRQs with no new progress localize a storm. Poll mode is named degradation, not an unnoticed green IRQ gate. |
| Wrong analog versus HDMI codec [H; L] | Selected function and analog widget graph must match the approved endpoint. HDMI-only graph or absent analog pins refuses route selection rather than claiming success from DMA. |
| Conexant EAPD/pin amps and command stalls [L `cx_auto_parse_eapd`, `cx_probe`; B routing] | Compare codec/subsystem/graph and power/amp readbacks; serialize commands and record response progress. Cold boot and post-reset are separate observations; do not apply an unrelated codec's delay or EAPD polarity. |
| Conexant combo-jack/analog-mic versus DMIC quirks [L; H] | Before any later jack/capture build, record pin presence and selected ADC path. Internal-mic energy versus jack-dependent behavior discriminates routing; different G50 model SSIDs do not authorize a digital-mic fix here. No private verbs in rung 1. |
| Cyclic underrun silently replays old samples [S BDL semantics; Q backend buffers] | Submitted-frame count versus progress, software underrun/discontinuity, captured-file silence and stale-frequency detector. Hardware FIFOE may remain clear when software simply reuses stale cyclic data. |
| Revocation frees active DMA / controller never stops [S; existing DMA ownership convention] | Record generation, RUN/SRST timeout, bus-master state and live/quarantine page balance. Stop success permits release; timeout permits only bounded quarantine, never destructor-driven reuse. |
| Emulator buffering mistaken for driver latency [Q] | Record virtual timing, whole WAV length, one aligned onset and stop-tail measurement. Backend overrun trace versus guest XRUN separates emulator drops from missing producer periods. Graceful shutdown finalizes WAV headers. |
| Hardware DMA admitted on a global VT-d bool [local `iommu/mod.rs`] | Per-requester context/TES/topology/invalidation snapshot plus SID/address fault cell. Unit elsewhere enabled, identity context, scope ambiguity or invalidation timeout all refuse HDA. |

For a future authorized physical run, read `docs/runbook-baremetal-arthur-optiplex.md` for the established boot/access/durable-log methodology and supply a Lenovo-specific procedure without publishing personal paths or machine identifiers. The PL's live listening/observation plus durable serial/log capture proves physical output; no photo is required. Include low-volume left/right speaker, headphones, jack insertion/removal, mute/STOP and restart observations. A failed run must distinguish controller, transport, stream and route stages from the same captured record. None of this authorizes the blocked physical DMA run now.

## 6. Kill-switch and invariant budget

Proposed `audio-hda` is **default off**, including the product feature until explicitly adopted. All module declarations, discovery calls, HDA-specific classifier changes, IRQ registration, handle variants/match arms, grants, syscall arms, checked audio-admission additions and state allocations are behind it. Capture activation remains separately absent; test fault injection is under dedicated neo-test features. Do not add audio to a shared always-enabled umbrella. Runtime STOP/quarantine is recovery; compile-time feature removal is the strict kill-switch.

For default, desktop, usb-host and product kernels, build parent baseline and candidate with identical toolchain, configuration, inputs, paths and feature sets with audio off; compare each loadable ELF section byte-for-byte and report `.text`/`.rodata` hashes as well. Normalize only nonloadable debug/provenance metadata explicitly excluded by the existing comparison convention. A changed loadable byte is a failed kill-switch, not an explanation about unused code. Run the prior applicable quick QEMU family and existing VT-d/DMA/cap graph gates; the new feature-off scenario with an attached HDA function must show no audio hardware interaction or grant. Enabled builds without an audio grant must never emit the fixture tone.

**No I-19 is proposed.** The ledger has 18 rows and already requires consolidation before another cross-cutting row. This design instantiates I-14 (IRQ/CPU/DMA containment), I-15 (cap attenuation, with existing cap-graph revocation), I-13 (stale generation), I-12 (byte layout), I-2 (off equality), I-5/I-11 (lock/wait discipline) and I-18 (resource accounting). The local ownership rule “no DMA-reachable span is released before quiescence” is an I-14 implementation obligation, guarded by stuck-stop/reset/revoke and quarantine-balance gates in the same PR that introduces DMA. The stream authority rule is guarded by cap-grant/ancestor-revoke/copy-race fixtures in the ABI PR. No new lock primitive; no AI lock in IRQ. Any new unsafe MMIO/DMA boundary must be enumerated and reviewed as an explicit driver mechanism, never a hidden unrelated rider. If implementation discovers a genuinely uncovered invariant, stop that scope expansion and route the ledger consolidation/design decision before adding it.

## 7. Build plan and review gates

Each build RETURN includes the exact branch/head, diff scope, independent gate artifacts and real CI URLs; docs-only rung 0 has no claimed kernel/QEMU gate. Use the current CLAUDE.md quick-per-PR/full-per-batch ritual, stagger kernel gates with the PM, and do not merge another worker's work or bank to main from this seat.

| PR / rung | Concrete scope | Gate before merge / acceptance | Review kind |
|---|---|---|---|
| **R1A — containment and HDA transport** | Default-off module and pure layout/state logic; audio requester admission with checked topology/TES/invalidation; fenced CORB/RIRB/BDL ownership; reset/discovery and bounded ISR/service; no user tone shortcut accepted as final rung 1 | Literal command/RIRB/BDLE/FMT fixtures; ring/reset/timeout KATs; QEMU codec identity through command DMA; this requester's read/write DMA-fault cells, no-IOMMU refusal, storm/direct-reclaim and quarantine balance; feature-off equality; prior VT-d family | Cross-family driver/DMA/security review, plus a second reviewer outside the standing pair for the containment boundary; GPT-6.1-Sol high for shared memory/IRQ/IOMMU changes, following current routing. Jarvis-authored changes need a different-family reviewer. No reviewer is dispatched by this THINK. |
| **R1B — playback cap, PCM and tone** | Separate cap kinds/stream ancestry, copied PCM syscalls and config ABI, trusted fixture process; no capture activation; bounded underrun/STOP/revoke/restart | Public-process WAV oracle **all §4 cells**, cap graph/copy-vs-revoke race and malformed ABI fixtures; NEO_SMP=4 authority/governance cell; applicable quick QEMU and full batch gate; off equality. Rung 1 is accepted only when both R1A and R1B are banked and the independent WAV artifacts pass | New-syscall/ABI and capability security review; two reviewers as a big rung (one outside standing pair), cross-family against author. Explicit byte-oracle and cap-graph linearization check. Any new SMP-core work gets the core review route rather than the contained-driver route. |
| **R2A — Lenovo route and diagnostic/runbook PR** | Controller/codec/subsystem/graph matching, standard Conexant speaker/headphone route, conservative gain and jack policy, persistent discriminators; actual identity inventory; no private verb cargo-culting | Host graph fixture and wrong-ID/graph negatives, generic QEMU regression and off equality. Hardware execution remains held by §2. If the actual graph needs a private control, obtain raw permissive/spec provenance and review it before implementation | Contained driver/codec review across model families, normally GPT-6-Luna high under routing; DMA/IRQ changes promote to GPT-6.1-Sol high. Named hardware failure/discriminator checklist. |
| **R2B — physical admission dependency, if available** | Independently dispatched AMD-Vi/domain support or a separately ratified I-14 relaxation; alternatively document that the Lenovo exposes no usable IOMMU | For real remapping: device-specific blocked-DMA and failure/quiescence evidence, proper architecture/security review and amended docs. Arena-only is **not** relabeled c2. No-IOMMU outcome leaves hardware acceptance blocked without blocking QEMU progress | DMA containment/security and architecture review with independent second lens, PL ratification of any relaxation; not bundled into codec work. |
| **R2 acceptance — controlled physical playback** | After R2A and the recorded containment disposition, approved low-volume speaker/headphone/channel/jack/STOP/reset run using the actual graph | §5's conclusive durable diagnostics plus PL listening observations; QEMU remains green. No codec success claim from enumeration alone, no Lenovo sound claim from an Intel/USB or emulator run | PM verifies evidence against the design; PL owns the hardware run/acceptance and the explicit containment decision. |

Capture is rung 3: the already-directional config/stream/read contract gains implementation and a trusted live indicator, deterministic input backend and capture-specific revoke/privacy gates. Speech inference, UAC isochronous transport, SOF/SoundWire, wake-from-sleep and firmware redistribution stay separate later rungs.

## 8. Source and exact-value bank

- **[S] Intel HDA specification, revision 1.0a**, downloaded raw with curl: [PDF](https://www.intel.com/content/dam/www/public/us/en/documents/product-specifications/high-definition-audio-specification.pdf). Retrieved 2026-12-04; SHA-256 `5974a446d914273a9d67dc1814ed26562197b4a40171361f8ca89128e2d2d78e`. Read locally: §3.3 register tables, §3.4 optional immediate commands, §3.5 IRQ tree, §3.6 DMA layouts, §3.7 PCM format, §§4.2–4.5 reset/discovery/command/stream sequencing, §7.3 verbs/parameters. The 100 us/521 us constraints, minimum two BDL entries, 128-byte alignment, status access widths and reset handshakes come from these literal tables/text.
- **[B] FreeBSD**, commit `de89d4ab0773cc0b68ed191c2184621e2db060f6`, raw BSD-2-Clause sources: [controller](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hdac.c), [controller registers](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hdac_reg.h), [codec verbs/parameters](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hda_reg.h), [widget routing](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hdaa.c), [quirk bank](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/sound/pci/hda/hdaa_patches.c). Fetched with curl; local controller-header SHA-256 `aac924cee053cd166678d423fa6b2cba379e7bd669153a8808fe30270a3dd6b9`, codec-header SHA-256 `bf42a38bc10590b6c6588973ffccb289b4bb8c536795e552a5ef9da508266cc5`. Any later port preserves applicable file notices and ADR-026 provenance; this relay copies no driver implementation.
- **[O] OpenBSD**, commit `aac78ac89d5fa22c5ee8a4bfd6ab7c9bfa852a0a`, [raw azalia controller](https://raw.githubusercontent.com/openbsd/src/aac78ac89d5fa22c5ee8a4bfd6ab7c9bfa852a0a/sys/dev/pci/azalia.c), fetched with curl, BSD notice in file. Cross-check for controller/codec setup and IRQ/stream handling.
- **[L] Linux behavioral references**, commit `007722b8211f7b34fdf21b1e6a9c32497633ea29`, [raw Conexant source](https://raw.githubusercontent.com/torvalds/linux/007722b8211f7b34fdf21b1e6a9c32497633ea29/sound/hda/codecs/conexant.c), fetched with curl; [HDA troubleshooting notes](https://www.kernel.org/doc/html/latest/sound/hd-audio/notes.html) as the prior banked troubleshooting reference. GPL implementation is not ported. `cx_auto_parse_eapd`, `cx_probe`, `cxt_update_headset_mode` and identity-specific fixup tables seed §5; no Linux-only private verb value is made a required implementation constant here.
- **[Q] QEMU**, commit `f210851c088e477e9b79fa906b60c4f15a8bb011`, raw [controller](https://raw.githubusercontent.com/qemu/qemu/f210851c088e477e9b79fa906b60c4f15a8bb011/hw/audio/intel-hda.c), [codec](https://raw.githubusercontent.com/qemu/qemu/f210851c088e477e9b79fa906b60c4f15a8bb011/hw/audio/hda-codec.c), [WAV backend](https://raw.githubusercontent.com/qemu/qemu/f210851c088e477e9b79fa906b60c4f15a8bb011/audio/wavaudio.c), [audio timer/rate controller](https://raw.githubusercontent.com/qemu/qemu/f210851c088e477e9b79fa906b60c4f15a8bb011/audio/audio-mixeng-be.c), [option definitions](https://raw.githubusercontent.com/qemu/qemu/f210851c088e477e9b79fa906b60c4f15a8bb011/qemu-options.hx); fetched with curl. These establish emulator semantics, virtual audio clock, explicit WAV options, no WAV input voice and header finalization on close. [Official invocation documentation](https://www.qemu.org/docs/master/system/invocation.html) corroborates the launch syntax; the pinned raw files supply exact options. QEMU is an oracle dependency, not a license source for the new driver.
- **[H] Board route evidence inherited from relay 443**, [raw ALSA attachment](https://bugs.launchpad.net/bugs/1456656/+attachment/4402707/+files/AlsaInfo.txt), original retrieval SHA-256 `23b01a75cd591eb98904347d5707f56a140413ab38bb0fe25ac1d16bb4998cf2`, and `docs/RESEARCH-2026-12-04-arthur-voice-FINDINGS.md` §1. Re-fetch timed out here, so the actual-board graph/readback remains a gate; no private fields from the diagnostic are reproduced. IOMMU facts come from `docs/THINK-2026-12-04-lenovo-80e3-bringup.md` §1.7, not a guess based on the CPU vendor.

RETURN validation: documentation scope and literal examples checked locally; no kernel build or audio playback was run, and no physical containment exception was exercised. Keep this docs-only worker folder as dispatched.
