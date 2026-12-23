# RETURN 1012 — neo-test retry visibility re-check

Reviewed `backup/neo-test-retry-visibility`, exact range `634936742..22c56460d` (tip `22c56460d`), including the classifier, xtask tests, and current CI workflow.

## (a) Classifier order — open

- **Closed:** The refused-monitor plus guest FAIL-frame case is `GuestFailFrame`, and the FAIL status case is `GuestFailStatus`. The ordered checks are at `tools/xtask/src/neo_test_retry.rs:126-138`; guest FAIL status and frame precede build and host error. The regression test executes the real refused monitor connect path, reads a serial log containing BEGIN and FAIL, checks both non-verdict exit and timeout endings, then checks the FAIL status case at `tools/xtask/src/neo_test_retry_tests.rs:663-710`. `GuestFailFrame` and `GuestFailStatus` are not retried under infrastructure-only policy (`neo_test_retry.rs:63-76`).
- **Closed:** Build failure precedes host error (`neo_test_retry.rs:133-137`); tests cover guest verdicts winning over build/host error and build winning over host error (`neo_test_retry_tests.rs:97-132`).
- **Closed:** The former timeout assertion now expects `GuestFailFrame` when FAIL precedes timeout (`neo_test_retry_tests.rs:64-78`). This is the changed class (`TimeoutAfterBegin` before), and both classes are final under infrastructure-only retry policy.
- **Open:** The stated rationale for host error above timeout and host assertion is reasonable for ambiguous missing output: a failed attach can prevent input and cause a hang or missing host-observed output (`neo_test_retry.rs:122-125`). But the classifier cannot distinguish that from a scenario failure that coincides with a host error. Concrete input: `host_error=true`, `build_failed=false`, `qemu_runs=1`, `last_end=Code(GUEST_PASS_STATUS)`, `serial_fail=false`, and the attempt returns an error because a scenario-specific host assertion failed. The classifier returns `HostAttach` at `neo_test_retry.rs:136-137`; `HostAttach` is retried (`neo_test_retry.rs:66-75`). A host assertion without the host error would be final (`neo_test_retry.rs:139-147`), so this input retries a possible scenario-owned failure. The new FAIL-frame case is safe, but this separate precedence collision remains open; its resolution requires accepting that ambiguity or retaining extra facts to tell attach-caused missing output from an independent failed assertion.

## (b) Setup error recording and CI visibility — closed

- **Closed:** The serial read-timeout setup, HMP write-timeout setup, and accelerator helper socket-not-created error are all wrapped in `host_error` at `tools/xtask/src/main.rs:19546-19549`, `19773-19777`, and `20267-20272` respectively. The message-pinning source test includes all three among fifteen pinned messages and checks for nearby host-error recording (`tools/xtask/src/neo_test_retry_tests.rs:714-748`). The test is textual for those message pins; the refused-monitor connection itself is exercised for real in the test cited above.
- **Closed:** The monitor dump after a timeout remains unrecorded by design; it is output collection after the attempt outcome, not an attach/setup failure that should change retry classification.
- **Closed:** The CI workflow collects and uploads serial logs for scenarios that passed only after retry (`.github/workflows/ci.yml:747-780`), complementing failure uploads.

**The range is not clear for its PR:** item (a) remains open for the host-error/host-assertion overlap described above. No build, QEMU run, or test suite was run for this documentation-only re-check.

Last line: no throwaway checkout or worktree was made, no build output was created, and no cleanup was needed.
