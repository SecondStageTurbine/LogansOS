<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: relay 869 — TCP close THINK narrow re-read

Reviewed `docs/THINK-2026-12-07-tcp-close-fin.md` at `56bbf2f50` (the named
tip of `backup/tcp-close-fin`), against the requested range `7f59858ae..56bbf2f50`.

1. **CLOSED** — `docs/THINK-2026-12-07-tcp-close-fin.md:85-98`. The note plainly
   calls 60 seconds a deliberate deviation from RFC 1122's 2×MSL, says RFC
   9293's MSL is two minutes (therefore four minutes for 2×MSL), and states
   the consequence of an old segment delayed beyond 60 seconds. I checked the
   cited precedents: Linux commit `09a36f38` defines `TCP_TIMEWAIT_LEN` as
   `(60*HZ)` / about 60 seconds, and FreeBSD commit `fc71b89d` defines
   `TCPTV_MSL` as 30 seconds, making 2×MSL 60 seconds.

2. **OPEN** — `docs/THINK-2026-12-07-tcp-close-fin.md:99-108,120-124`.
   The cap behavior is stated, the skip is counted by
   `tcp::time_wait_overflows()`, and the host-free check makes the overflow
   visible. The old-segment consequence is stated for the 60-second
   deviation at lines 88-92 and referred to at line 108. But the note does
   not analyze whether a remote peer can cheaply drive 1024 entries into the
   table (for example, by inducing enough distinct connections to close within
   one TIME-WAIT period), nor what admission/rate/quota property limits that
   pressure. That leaves the cap's safety argument incomplete for a design
   note.

3. **CLOSED** — `docs/THINK-2026-12-07-tcp-close-fin.md:109-119` and
   `192-195`. The 1024-entry TIME-WAIT estimate is 128 KiB, and the note
   correctly bounds the retained orphan state by at most 64 connections while
   explicitly admitting that each orphan's unacknowledged data has no fixed
   ceiling today because `cubic.cwnd` has no fixed design bound. The combined
   statement is therefore 64 connections' unacknowledged data plus the
   bounded TIME-WAIT table, not a falsely constant total.

4. **CLOSED** — `7f59858ae..56bbf2f50` changes only
   `docs/THINK-2026-12-07-tcp-close-fin.md`; no other file changed in the
   requested range.

Ran: `git fetch origin`; read the standing dispatch and relay-queue line;
inspected the named commit, full note line-numbered, range diff, and diff
check; verified the cited RFC and raw Linux/FreeBSD precedent files. Did not
run QEMU, a build, or tests because this was a docs-only re-read.

Removed: nothing; no throwaway checkout, build output, or other temporary
artifact was created.
