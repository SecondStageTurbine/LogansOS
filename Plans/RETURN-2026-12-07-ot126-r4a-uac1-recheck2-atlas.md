# RETURN: OT-126 R4A UAC1 parser re-check 2

Reviewed Seat O commit `f01201398deb140ae46c96cb06d27f7393b502bd` (`f01201398`), one commit on `797a33e12`.

1. **PASS** — The rule at the top of `kernel/src/drivers/usb/uac1_logic.rs:44-52` states that standard configuration, interface, and endpoint descriptors may be longer, with extra bytes ignored; shorter descriptors refuse; class-specific lengths remain exact. The cited FreeBSD parser lines support this: `usb_parse.c:141-142` accepts an interface at `bLength >= sizeof`, and `usb_parse.c:210` rejects an endpoint only below its size. The source is [FreeBSD `usb_parse.c` at `de89d4ab0773`](https://raw.githubusercontent.com/freebsd/freebsd-src/de89d4ab0773cc0b68ed191c2184621e2db060f6/sys/dev/usb/usb_parse.c).

2. **PASS** — `kernel/src/drivers/usb/uac1_logic.rs:829-845` accepts audio endpoints at length 7 or greater, reads `bRefresh` only when `len >= 8`, and reads `bSynchAddress` only when `len >= 9`; the only unconditional endpoint reads are bytes 2 through 6. Thus lengths 7 and 8 cannot read past their own descriptor. At `:850-863`, the feedback rule requires the data endpoint's `synch_address` to be present, nonzero, and equal to the feedback address; a 7- or 8-byte data endpoint has `None`, so it refuses when it cannot name the feedback endpoint, with no default. The endpoint behavior is covered by `tools/uac1-logic-tests/src/tests.rs:269-290` and the feedback negatives by `:694-725`.

3. **PASS** — `tools/uac1-logic-tests/src/tests.rs:643-689` accepts the 10-byte configuration, interface, and endpoint variants with the same parsed result; refuses 8-byte configuration and interface descriptors; and refuses a class-specific output-terminal descriptor at 10 bytes. The focused suite passes: 19 passed, 0 failed.

4. **PASS** — `git diff --name-status 797a33e12 f01201398` shows only the intended three files: `kernel/src/drivers/usb/uac1_logic.rs`, `tools/uac1-logic-tests/src/tests.rs`, and `Plans/PR-BODY-2026-12-07-ot126-r4a.md`; no unrelated source or test changes were introduced.

R4A is cleared.
