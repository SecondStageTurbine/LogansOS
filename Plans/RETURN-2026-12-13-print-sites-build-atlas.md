<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 1016 — print-sites build

Reviewed exactly `2e1bdf12d..e2f3688956572cfd8cb29090fc6993b5cbb0a583`
on `claude/print-sites-build`: one commit, with the named B0 head as its
parent. The fetched branch tip equals the named commit. Read the cleared
design at `d6cfee614`, the relay-954/963 RETURNS, and relay 994's B0 RETURN.
References below are to the build commit unless explicitly marked THINK;
THINK means `docs/THINK-2026-12-13-print-sites-followup.md` at `d6cfee614`.

**Result: FAIL item 9; PASS items 1–8 and 10 with the qualifications
below.** The failures are controls that cannot distinguish the intended
implementation, an admission checker that accepts reversed replay, and
the reduced mouse recovery leg. No production scheduling or throttle
failure was demonstrated.

1. **PASS — returning exits replay after unlock; panic-abort loses the
   recorder.** `kernel/src/ai/admission.rs:462` declares `traces` before
   `queues` at :463. The closure includes both `?` exits (:464, :473) and
   the successful early return (:493). Reverse local destruction releases
   the guard before `Traces::drop`; the flush is outside the closure at
   :507, after replay has staged its lines. `cancel_pid` likewise declares
   the recorder first (:577), and explicitly drops the guard at :605 before
   returning; its disabled-cancellation return (:573) precedes both locals.
   Neither cancellation nor the recorder adds a sink flush. The eight-slot
   array (:180, :188), append/count logic (:218), and destructor (:232)
   preserve the first eight events and emit exactly one later-event summary
   with count and first/last sequence. Both failed-wake events still execute
   and every withdrawal is still processed after the recorder fills.

   This does **not** promise replay on an actual kernel panic. Both profiles
   have `panic = "abort"` (`Cargo.toml:188`, :191), and the panic handler
   never returns (`kernel/src/panic.rs:28`). Panic during the locked section
   does not unwind either local: the guard is not normally released and
   **every event recorded by that invocation is lost**, including its
   omission summary and all events the summary represents. Other stranded
   invocations can lose their records too. A hypothetical unwinding build
   would drop the guard before the recorder, but that is not this kernel.
   Ordinary admission-section force-kill protection remains in place
   (`admission.rs:436`, :445), as required by THINK A.2.

   In the enabled production admission code, `complete` and `cancel_pid`
   contain no trace print while their guard is live. The retained exception
   is **`submit_and_park`'s `DEFERRED` line**, :393, before the park consumes
   the guard at :399. It remains stage-only through :663, but still does
   UART work under `QUEUES`; panic diagnostics can also execute while a
   panicking caller has stranded that lock. The deliberate test control
   prints under it at :214. Thus a blanket claim that nothing ever prints
   with `QUEUES` held would be false; the scoped production change matches
   the cleared exception.

2. **PASS — trace order is separate from FIFO order.** `TRACE_SEQ` and its
   relaxed increment are at `admission.rs:117`, :121. Every production
   allocation is inside the same queues critical section: both `submit`
   arms (:285, :299), `submit_and_park`'s admit (:376) and defer (:393), both
   `complete` events (:482, :496), and cancellation (:595). There is one
   allocation per event. Mutual exclusion supplies decision order across
   CPUs; the atomic supplies unique consecutive numbers, before eventual
   integer wrap. `NEXT_SEQ` remains the FIFO submission counter at :110,
   :266 and :340; neither its placement nor its semantics changes.
   Consecutive allocation is not a promise of gap-free UART output:
   recorder omission, transport loss and fatal stops can hide numbers.
   CPU A can unlock after recording n, CPU B decide and print n+1, and A
   then print n; sorting by sequence recovers decision order.

3. **PASS by bounded storage and caller-stack inspection; not a measured
   stack watermark.** `TraceEvent` (:129) contains integers and a static
   string slice; `Traces` (:188) contains eight optional events plus four
   eight-byte count/range fields. The supplied x86-64 layout estimate is
   `8 * 40 + 4 * 8 = 352` bytes per recorder, about 1.1% of a 32 KiB
   kernel stack. Rust layout and compiler spills mean this is a computed
   object-size estimate, not a measured total frame size. Its size does not
   grow with queue length, and the failed-wake loop does not recurse.
   The live `complete` call is in `run_scheduled` (:445); cancellation is
   called from the kill and user-fault teardown paths
   (`kernel/src/sched/process.rs:5804`, :6362). Spawned kernel threads and
   user threads' kernel stacks use 32 KiB, or 256 KiB for the real-brain
   scenario (`kernel/src/sched/thread.rs:58`, :65, :492). User-fault kill
   runs on that kernel stack: #PF/#GP have no IST override
   (`kernel/src/arch/x86_64/idt.rs:283`, :287), unlike NMI/double fault/timer
   (:297). These functions do not newly run on those special stacks. The
   bounded addition is reasonable on the actual caller stacks; no claim
   of measured worst-case remaining headroom is made.

4. **PASS — one atomic throttle implementation, independent per-site
   instances.** `kernel/src/drivers/console/serial_logic.rs:43` defines the
   shared type. `check` (:65) atomically claims a class bit with `fetch_or`;
   its sole clear-bit observer receives `New`, independent of the repeat
   budget. `repeat` (:77) saturates its counter, prints repeats 1–8,
   grants exactly one 8-to-9 transition the suppression verdict, then stays
   silent. `serial.rs:1145` prints both `New` and `Repeat`, the suppression
   verdict's replacement line, and nothing for `Silent`.

   Racing-claim schedule, including an exhausted budget: A claims an unseen
   class and pauses; B sees the bit set and gets a silent repeat; A resumes
   and prints its `New` line. B cannot consume A's entitlement. The claim
   guarantees an entitled caller, not chronological wire order or survival
   of a fatal stop between claim and print. My two-thread barrier probe
   repeated this exhausted-budget race 100 times: exactly one `New` and
   one `Silent` each time. Existing contention KATs also establish eight
   repeats and one suppression winner. The four USB sites use raw 8-bit
   completion classes; accelerator failures use the bounded classes in 6.
   Suppression strings identify keyboard/mouse and `EP_ERRORS`
   (`hid_keyboard.rs:374`, `hid_mouse.rs:329`), ECM pipe and `ep_errors`
   (`cdc_ecm.rs:667`, :716), or accelerator stream and `COMPLETIONS`
   (`virtio_accel.rs:819`, :828), all under `kernel/src/drivers/`.

5. **PASS — production handling is outside the print decision.** Keyboard
   and mouse increment `EP_ERRORS` before the helper and repost afterwards
   (`kernel/src/drivers/usb/hid_keyboard.rs:365`, :378;
   `hid_mouse.rs:320`, :333). ECM updates its code/error totals before
   printing, recycles TX buffers independently, and reposts error/empty RX
   buffers (`cdc_ecm.rs:655`, :671, :707, :721). Accelerator completion
   publication, DMA ownership accounting, completion/IRQ totals and ISR
   acknowledgement all precede the print split
   (`kernel/src/drivers/accel/virtio_accel.rs:779`). No production counter
   width, overflow behavior, wake, recycle or repost is altered. The decode
   rewrites intentionally change test behavior only and are cfg-gated.

6. **PASS — accelerator failures use the actual completion result.** The
   driver's `ok` includes descriptor id, status and both length checks
   (`virtio_accel.rs:760`); it also determines the caller's Complete/Failed
   result at :766. The print split uses that same `ok` (:813), with separate
   success and failure throttles (:1275). `failure_class` (:1260) maps the
   five known nonzero statuses separately, status-zero failure to malformed,
   and every other status to unknown. The printed malformed suffix is at
   :807. Successes cannot exhaust failure visibility. Different unknown
   raw statuses intentionally share one class; their later detail lines can
   disappear after the failure repeat budget is exhausted. Success has no
   first-class exception: eight success lines, then its suppression line.

7. **PASS for executable attributes and OFF MODE source preservation;
   byte equality is seat-reported.** `kernel/src/sync/switch_mutex.rs:313`
   appends a separate cfg'd impl containing the raw-bit accessor (:320).
   I byte-compared the source: the entire B0 file is an exact prefix of
   the new file. No earlier function's attributes, body, source location
   or debug lock-order key moves there. The disabled `complete` and
   `cancel_pid` function texts are exactly B0's (:513, :610). Across the
   remaining diff I found no displaced executable cfg/inline/track-caller/
   test attribute. Disabled USB/accelerator paths retain their original
   prints; unused pure throttle routines need not be linked. The supplied
   equal image-A `.text` digests against B0 support the off-mode gate; I
   did not rebuild the ELFs or independently compare those digests.

   Documentation blemishes prevent an unqualified claim about *all*
   attributes: the mouse function's first `///` line now attaches to the
   new static (`hid_mouse.rs:340`), and existing F7/R1-4 test documentation
   now attaches to the new completion-line test (`tools/xtask/src/main.rs:32871`).
   Rustdoc comments are attributes too. Restore those comments to their
   original items; neither changes code-generation attributes or lock keys.

8. **PASS — product activation matches the intended functionality, with
   an explicit diagnostic tradeoff.** Both features are in
   `PRODUCT_IMAGE_KERNEL_FEATURES` (`tools/xtask/src/main.rs:9862`). That
   enables the changes the cleared note describes; THINK D specifies the
   off/on contract but does not explicitly mandate a product-default choice.
   This build makes that choice openly. The supplied **+1,792 bytes of
   text** is the seat's measurement, not mine. The six throttle instances
   also have an estimated 240 bytes of static storage including alignment;
   the success instance uses the same type although it needs only its budget.

   Product gains shorter queues lock holds, recoverable decision order and
   bounded repeat-print traffic. It loses individual admission detail after
   eight recorded events per call (replaced by an omission summary), all
   stranded recorder diagnostics on fatal stop, and completion details
   after the shared repeat allowance: repeated keyboard/mouse interrupt
   error lines, ECM bulk-in/out error lines, and repeated accelerator
   failure lines. A previously unseen USB code or accelerator failure class
   still prints. New *raw* unknown accelerator statuses need not print if
   the unknown class was already seen and its budget is exhausted. Ordinary
   accelerator success completion lines beyond the first eight also go.
   Existing totals remain available. First occurrences and allowed repeats
   still print under the device locks, including the accelerator ISR;
   this bounds frequency, not UART wait duration or endpoint recovery.

9. **FAIL — several advertised discriminators do not discriminate.** The
   returning-exit/8/10/9/40-event fixtures are wired at
   `kernel/src/test_harness.rs:23292`; the raw lock-bit control does detect
   under-lock replay (:23363). The SMP fixture requires an observed
   inversion (:23445), with its pause after unlock
   (`admission.rs:789`), rather than merely allowing wire reordering. HID
   real traffic, list-empty barriers and fresh input checks, and ECM's new
   DHCP exchange/TX progress check are meaningful. However:

   - **TX every-line control passes the line oracle.** Inject `4` eight
     times, then `6` (`test_harness.rs:22992`). All nine are printed by the
     intended throttle: first 4, seven repeats, first 6. The bypass control
     (`serial.rs:1132`) prints exactly the same nine lines, with no
     suppression. `completion_line_counts` explicitly expects those counts
     (`tools/xtask/src/main.rs:23806`). My host probe fed that every-line
     transcript to the actual checker and got `Ok(())`. Drive the repeat
     budget past suppression before introducing code 6, and pin both
     bypass and no-new-class controls against the revised transcript.

   - **All three accelerator no-new-rule controls pass the line oracle.**
     Each leg starts with 12 successes and a fresh, independent failure
     budget. Shape/malformed then inject one failure; unknown injects two
     (`test_harness.rs:23027`). With the new-class rule disabled
     (`serial.rs:1136`), those are still repeat 1, or repeats 1 and 2, and
     print exactly as the normal implementation does. The success budget
     is unchanged. My probes used the actual throttle and checker routines
     and produced identical accepted normal/control transcripts for all
     three legs (:23813). Pre-exhaust the failure repeat budget with one
     failure class, then inject a different known/malformed/unknown class;
     retain the present success-versus-failure and caller-result checks.

   - **Admission per-call replay order is not checked.** At
     `tools/xtask/src/main.rs:23946`, `last_in_run` is assigned without an
     increasing-order check. The non-SMP branch only checks aggregate
     omission counts (:24004), ignoring the reported withdrawal ranges.
     Concrete sequence: in the four-gone-principals leg, replay the first
     failed-wake pair as seq 6 then 5, followed by 7–12 in order. All numbers
     still occur once and all later omission ranges remain valid. My host
     probe supplied the seven-leg ranges and [2,1,32] omission counts with
     exactly that inversion; the checker accepted it. Check increasing
     event order within each returning-call range, exact expected event
     kinds/principals and omission bounds, while continuing to permit
     cross-call wire inversion in the SMP fixture. Add a rejecting KAT for
     this transcript; the current missing/duplicate-sequence KATs miss it.

   The mouse recovery fixture also exercises one fresh large move
   (`test_harness.rs:23123`), whereas cleared THINK B.3:310 specifies five
   fresh pointer events. One proves some subsequent progress, but restore
   the five independently observed events or explicitly revise that
   acceptance requirement. No existing test, timeout or production guard
   was deleted or relaxed by the diff; these are holes/deviations in the
   newly supplied tests. I ran no guest scenarios or guest controls.
   In particular, **none of the three accelerator guest legs was run
   locally**; they require CI's test device. Host transcript simulation is
   not an accelerator-device result.

10. **PASS — consultation is present in the explicitly referenced cleared
    design.** THINK C:334 has the required CP-71/111/115/2/3/9/11 table,
    and its production reasoning holds: stage-only replay, Copy payloads,
    accepted retained lock-held prints and locked sequence allocation. Its
    claimed test discriminators need the corrections in 9. This adapts
    existing logging/driver paths, with no new chip/protocol bringup or
    apparent imported implementation requiring a separate new external-source
    survey. Existing pitfall sources remain applicable; no new licence/date
    claim is made by this build.

    Packaging note: the range changes twelve code/config files and no
    documentation. The referenced THINK path does not exist at e2f368895;
    it exists at the separately reviewed d6cfee614 supplied by this relay.
    B0's inherited CP-125 at `docs/concurrency-pitfalls.md:4995` documents
    the panic/UART race, not these recorder/throttle paths. Carrying the
    cleared note with the build/PR would make its code references usable
    from that checkout; update its discriminator claims when fixing 9.
    I do not treat the absence of a duplicate table in the code commit as
    missing consultation when the exact preceding note is explicitly
    supplied.

Validation: fetched and read the standing dispatch/queue, exact commit diff
and caller code; semantic-search health was unavailable, so used direct
reads and exact searches. Ran `cargo test -p serial-logic-tests --offline`
(7 passed), and the focused xtask tests
`completion_line_counts_reject_every_line_and_a_hidden_new_code` and
`admission_trace_lines` (one passed each). Compiled a temporary host probe
using verbatim copies of this commit's transcript-checker functions and
the actual throttle module: four probes passed, establishing TX bypass
acceptance, all three accelerator no-new-rule acceptances, reversed
per-call replay acceptance, and the two-CPU unseen-class claim result.
Source comparisons confirmed the two verbatim off functions and the
unchanged B0 prefix of SwitchMutex. Range whitespace check passed.
No kernel/image build, QEMU, hardware test, CI dispatch, close gate or
disk reclaim was run. Equal text digests and +1,792 text bytes remain
seat-reported. Only this RETURN is committed.

Cleanup: after pushing, ran cargo clean in `.relay1016-review`, removed its relay-created probe source and detached worktree, and pruned the registration; no build output was created outside the worker folder, and pre-existing files/worktrees were left untouched.
