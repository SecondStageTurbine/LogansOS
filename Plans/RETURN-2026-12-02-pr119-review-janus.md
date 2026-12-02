<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN: PR #119 DNS name fix review — Janus

**Reviewed:** `ee552fe5c3399a17c4a2dfdfeff4eda38fcb58c4` (against `ef240834d3ff3045611d45d45e391ceba0929cfb`).

## 1. Bounds in `read_name`

- **PASS** — Every starting offset is checked before packet indexing; pointer second-byte and label-slice bounds are checked before access, and each loop either advances, follows a bounded pointer, or returns (`kernel/src/net/dns_name_logic.rs:71-114`).
- **PASS** — No more than 16 pointers are followed, and revisiting a pointer target is refused (`kernel/src/net/dns_name_logic.rs:69-85`).
- **PASS** — Labels do not use the pointer budget; 127 one-byte labels decode (`kernel/src/net/dns_name_logic.rs:95-113`; `tools/net-rx-logic-tests/src/dns_name_tests.rs:31-37`).
- **PASS** — Dotted text length is incremented and rejected above 253 before UTF-8 conversion or copying each label (`kernel/src/net/dns_name_logic.rs:105-112`).
- **PASS** — Uncompressed names return just past root; compressed names save and return the offset just past the first pointer (`kernel/src/net/dns_name_logic.rs:86-99`).
- **PASS** — Reserved `01`/`10` length bits are rejected, as are labels longer than 63 (`kernel/src/net/dns_name_logic.rs:92-103`; KATs at `tools/net-rx-logic-tests/src/dns_name_tests.rs:97-114`).

## 2. Behaviour in `dns.rs`

- **PASS** — `validate_name` and `encode_name` preserve the previous validation, encoding, and error paths (`kernel/src/net/dns_name_logic.rs:30-60`; wrappers at `kernel/src/net/dns.rs:506-512`).
- **PASS** — `NameError::Invalid` and `NameError::BufferTooSmall` map to their same-named `DnsError` variants (`kernel/src/net/dns.rs:497-503`).
- **PASS** — `MAX_NAME_LEN` remains 253 (`kernel/src/net/dns_name_logic.rs:16-17`; `kernel/src/net/dns.rs:25`). Call sites of `validate_name`, `encode_name`, and `read_name` remain the same (`kernel/src/net/dns.rs:253,295,429,441`), and the wrappers retain their prior signatures (`kernel/src/net/dns.rs:506-515`).

## 3. Tests

- **PASS** — Packet inputs are directly laid out from label and pointer bytes; only the round-trip KAT uses `encode_name` to build its input (`tools/net-rx-logic-tests/src/dns_name_tests.rs:9-16,23-115,117-138`).
- **PASS** — The chain helper puts pointers at offsets `0, 2, 4, ...`, each targeting the next distinct pointer; its two cases build 16 and 17 pointers (`tools/net-rx-logic-tests/src/dns_name_tests.rs:74-94`).
- **PASS** — Restoring the old per-iteration budget makes the 16-label case fail: the old loop spends all 16 slots on labels before it can consume the root; the KAT explicitly covers 16 labels (`tools/net-rx-logic-tests/src/dns_name_tests.rs:31-37`; old implementation at the parent revision, `kernel/src/net/dns.rs:524-562`).

## 4. Prior art

- **PASS** — The PR body includes its prior-art section and names compression loops, reserved length bits, and the 255-octet limit. The KAT bank covers self and two-pointer loops, both reserved bit patterns, and over-limit names (`tools/net-rx-logic-tests/src/dns_name_tests.rs:64-71,97-114`; 253/255-byte boundary at `tools/net-rx-logic-tests/src/dns_name_tests.rs:40-53`).

**Review result:** all requested checks pass. No concrete failing packet found.
