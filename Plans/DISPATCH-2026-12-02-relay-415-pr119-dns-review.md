<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Relay 415: Janus, a code review of the DNS name fix (#119, step S3)

**MODEL** GPT-6-Luna, **EFFORT** high.
Why: it's contained code, one kernel subsystem (the DNS name parser) plus its host KATs, with no SMP core and no new
syscall.

- **Head:** `ee552fe5` on `claude/s3-dns-name-labels`, on `main` `ef240834`.
- **The PR body** states the defect, the bounds and the tests. The plan step is S3 of
  `Plans/PLAN-2026-12-02-robustness-survey.md`.

Answer each item pass or fail with the enforcing `file:line`. Give a concrete input (the packet bytes) for any fail.

1. **Bounds in `read_name`** (`kernel/src/net/dns_name_logic.rs`):
   - [ ] Every input returns: no loop runs forever and no index panics, for any `packet` and any start `off`.
   - [ ] At most 16 compression pointers are followed, and a pointer target seen twice is refused.
   - [ ] Labels don't consume the pointer budget, so a 127-label name decodes.
   - [ ] The decoded text never exceeds 253 bytes, and the check runs before each label is copied.
   - [ ] The returned end offset is right in both cases: just past the first pointer when compressed, and just past
     the root byte otherwise.
   - [ ] Reserved length bits (`01`, `10`) and label lengths over 63 are refused.
2. **Nothing else changed in behaviour** (`kernel/src/net/dns.rs`):
   - [ ] `validate_name` and `encode_name` behave exactly as before, including which error each case returns.
   - [ ] `NameError` maps to the same `DnsError` variants the old code returned.
   - [ ] `MAX_NAME_LEN` is still 253, and every caller of the three functions still compiles to the same use.
3. **The tests** (`tools/net-rx-logic-tests/src/dns_name_tests.rs`):
   - [ ] The packets are hand-laid from RFC 1035 and don't use `encode_name` to build their inputs (only the
     round-trip test may).
   - [ ] The pointer-chain test really builds 16 and 17 distinct pointers.
   - [ ] Restoring the old behaviour (counting labels against the hop budget) makes at least one test fail.
4. **The prior-art section** the build needed is present in the PR body, and its claims hold: the DNS traps it names
   are in the KAT bank.

**RETURN:** `Plans/RETURN-2026-12-02-pr119-review-janus.md` on `codex/pr119-review-janus`. Commit it and push it.
