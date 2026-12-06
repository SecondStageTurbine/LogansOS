<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 650: keys typed at Arthur are lost mid-line (Dexter, diagnosis)

MODEL: DeepSeek, EFFORT: high. A diagnosis job, not a build: one hard question, one reasoned answer.

BRANCH: `deepseek/lost-keys-dexter` (`git fetch origin && git checkout -B deepseek/lost-keys-dexter origin/main`).
RETURN: `Plans/RETURN-2026-12-06-lost-keys-dexter.md`, pushed on that branch.

Read with `git fetch origin && git show origin/main:Plans/DISPATCH-2026-12-06-relay-650-lost-keys-diagnosis.md`. Read
the code on `origin/main` (`6ade4c3f3` or later). RAG: `http://127.0.0.1:8404/health`; if it's down, note it and read
the files.

## The symptom (Seat L, three local runs on plain main)

`login_arthur_permission` fails 6 of 9 attempts on main. Every failure is the same: keys typed at Arthur vanish mid-line.
Arthur logs each key he receives:
- "read /neofs/notes.t" then Enter: the "xt" never arrived.
- "write /neofs/todollo": ".txt he" never arrived.
- several lines lose their last keys and the Enter, so the WM's 30 s idle lock fires and the step times out at 900 s.

The harness sends one HMP `sendkey` every 60 ms. The loss is inside the guest: the keyboard driver (i8042/PS/2 and its
ring), the kernel input path to the WM, the WM's routing (the parked loop and owed replies from #189 and #138, the SAK
latch), or Arthur's input channel. Seat L first saw it right after an action-log rotation; it predates OT-133.

## The question

Where are the keys dropped, and why? Trace a key from the i8042 interrupt to Arthur's read, name every buffer and every
place a key can be discarded or overwritten (ring full, a single-slot mailbox, a non-blocking send that drops on full,
a reader that takes one key per wake, a parked loop that skips input while it waits on a reply), and pick the one that
matches "the tail of a line is lost, the head arrives".

## Close condition

A **hypothesis plus a named falsification test**: the exact `file:line` where keys are lost, the mechanism, and a
concrete check (a counter or log line to add, a scenario timing to change, a unit test) whose result would prove the
hypothesis wrong. If you can't name such a test, say so; that is itself the finding. Rank a second candidate if the
first is not certain.

You can't push from pasted context alone, so commit the RETURN on the branch above and push it. Docs-only RETURN.
