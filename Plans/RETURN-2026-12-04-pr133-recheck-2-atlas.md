<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: Relay 469 — #133 OT-127 I0 second re-check

**Reviewer:** Atlas  
**Reviewed head:** `b57ff0646` (`claude/ot127-i0-workfield`)  
**Fix range:** `53689e25..b57ff0646`  
**Result:** changes requested. The Lens and Arthur release paths, active-front cap protection, and mutation-sensitive host KATs are present. The generation counter wraps, so it does not change on every possible reuse. The death scenario’s mutation run could not reach QEMU because this host lacks `/home/neo/limine`.

All reviewed source references below are at the dispatched head. The RETURN branch is based on `origin/main`, as dispatched.

## 1. A Lens that dies after it opened — PASS

`lens::watch` polls the stored process with `WAIT_FLAG_WNOHANG` (`userland/neo-init/src/desktop_session.rs:8673-8685`). On the first poll that observes exit, it releases `Surface::Lens`, hides the Lens, closes its session, releases the handles and logs the death (`:8681-8697`). `workfield::released` removes the member and syncs the resulting damage (`:8956-8974`), leaving Arthur's member and tether when applicable.

With `desktop-pointer`, `watch` runs every nonblocking iteration of the WM's poll loop (`desktop_session.rs:2106-2124`), before client turns and pointer handling. Thus release occurs on the next iteration that observes the exit; there is no fixed wall-clock polling interval. The per-iteration work is bounded by the nonblocking client turn processing and pointer tick. Without `desktop-pointer`, the fallback checks once per Arthur request (`:2087-2093`); if the WM is waiting for a request, there is no time bound from this polling path. The death scenario uses the pointer polling loop.

## 2. Arthur's containment releases his membership at reap — PASS

`contain_arthur` kills and reaps Arthur, then calls `workfield::released` before counting other clients and logging Arthur's failure (`userland/neo-init/src/desktop_session.rs:3524-3535`). The scenario oracle requires `released member=client tethers=0` before the failure and session-end lines (`tools/xtask/src/main.rs:23741-23764`). The previously reported input—open `list /`, launch Terminal and keep it alive, then kill Arthur—now reaches this release while Terminal remains alive.

## 3. `desktop_workfield_death_boot` starts from death and detects missing releases — FAIL (runtime mutation not verified here)

The scenario kills the Lens after its Workfield is shown (`userland/neo-init/src/desktop_session.rs:5018-5023`, `:8701-8708`). Its xtask oracle requires the Lens release with one tether, then Arthur release with zero tethers, in order (`tools/xtask/src/main.rs:23741-23764`). Removing either release leaves the corresponding required serial record absent, so the oracle is written to fail for either mutation.

I removed the Lens release and attempted `cargo xtask neo-test desktop_workfield_death_boot`. The command built the scenario until it needed Limine, then stopped before QEMU: `Limine directory /home/neo/limine does not exist`. I therefore cannot claim an observed runtime mutation failure locally. Dispatch-supplied evidence says the full tier is green on four shards (run `47373576699`); I did not rerun it.

## 4. Reused slots inherit no membership — FAIL on generation rollover

Membership and front comparisons use full `Surface` equality: `Room::holder` and membership operations use `Surface` values (`userland/neo-atrium/src/workfield.rs:100-138`), and frame lookup compares the full surface against `self.front` (`userland/neo-atrium/src/scene.rs:513-520`). WM front selection passes both slot and generation (`userland/neo-init/src/desktop_session.rs:4505-4511`); client generation is incremented on connect (`:4118-4122`), and reuse cleanup releases the ended identity including its generation (`:4701-4708`). I found no comparison that uses the slot alone.

However, the increment is `wrapping_add(1)` (`desktop_session.rs:4120`). After a full `u32` cycle of reuses, a slot returns to a prior generation and the same `(slot, generation)` key can alias a still-retained member. Concrete input: retain membership for slot 3 at generation 1 alongside a Lens member, then reuse slot 3 through a full `2^32` generation increments and bring generation 1 back to front; the old membership/tether matches again. The `a_reused_slot_inherits_no_membership_or_tether` KAT covers ordinary reuse, not rollover (`userland/neo-atrium/src/workfield_tests.rs:296-316`).

## 5. The eight-field cap preserves the front field — PASS

`Room::tidy` removes the oldest field that does not hold the current front surface (`userland/neo-atrium/src/workfield.rs:146-155`). Since a surface may belong to only one Workfield (`:95-99`) and the front is a single surface, at most one field can hold it. If all eight fields are populated, that one field is spared and the oldest of the other seven is evicted. If the front surface belongs to no Workfield—or no front is recorded—the oldest field is eligible and is evicted. The cap KAT checks turns 1–9 with turn 1 in front, then changes the front and verifies turn 1 is evicted next (`userland/neo-atrium/src/workfield_tests.rs:319-342`).

## 6. KATs and scenario mutation sensitivity — FAIL (scenario execution unavailable)

At the reviewed head, `cargo test -p neo-atrium --features workfield --lib workfield_tests -- --nocapture` passed: **11 passed, 0 failed, 1 ignored**. I tested two regressions in a detached worktree and restored both mutations afterward:

- Changed frame lookup to compare only client slots. `a_reused_slot_inherits_no_membership_or_tether` failed: the replacement client gained an extra tether (`workfield_tests.rs:314`).
- Changed cap selection to always evict the oldest. `the_cap_keeps_the_front_workfield` failed because turn 1 was dropped (`workfield_tests.rs:336`).

The scene oracle also has explicit assertions for both release calls (`tools/xtask/src/main.rs:23741-23764`), but I could not observe the death scenario fail under a release-removal mutation because the local QEMU run was blocked before launch by the missing Limine directory (item 3). Other KATs pass at the unmutated head; I did not independently mutate every KAT.

## 7. Nothing weakened in the fix range — PASS

I reviewed the complete `53689e25..b57ff064` diff. The scenario list changes from 59 to 60 by adding `desktop_workfield_death_boot` (`tools/xtask/src/main.rs:1295`, `:1593-1603`). The range adds the death scenario oracle and two host KATs for slot reuse and cap preservation. Existing geometry, transfer/release, Lens-hidden, and direct-launch assertions remain; I found no relaxed assertion, ignored test, budget increase, or removed gate in the range. `git diff --check` was clean.

## Validation performed

- Host Workfield suite: 11 passed, 0 failed, 1 ignored.
- Slot-only comparison mutation: reuse KAT failed as expected; restored.
- Unconditional oldest-first mutation: cap KAT failed as expected; restored.
- Lens-release-removal QEMU scenario attempt: blocked before QEMU by missing `/home/neo/limine`.
- Full four-shard tier: dispatch-supplied green run `47373576699`; not rerun locally.
