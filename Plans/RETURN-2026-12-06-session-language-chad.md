# RETURN: Session language for apps (Chad)

Reviewed `claude/session-language` from `712ba6e` to `463d1061` (7 files, no kernel changes).

RAG: `http://127.0.0.1:8404/health` was unreachable (`curl` connection refused); review used the requested diff and source.

1. **PASS — note byte and byte-oracle KAT.** `userland/libneo/src/atrium_launch.rs:351`, `:356`, `:367`, and `:378` encode/decode only `0xA0..=0xAF`, corresponding to language indices 0–15. The session protocol bytes checked by the KAT are ASCII `K`, `O`, `R`, `A`, `D`, `M`, and `m`; none overlap this range. `tools/atrium-logic-tests/src/lib.rs:2043`, `:2045`, `:2049`, `:2057`, `:2060`, and `:2063` pin the base, indices 0/1/15, reject index 16 and representative non-note/channel bytes, check no language byte decodes as a motion note, and check launch/change/dedup behavior.

2. **PASS — try-only delivery.** `userland/neo-init/src/desktop_session.rs:4033`, `:4042`, `:4045`, `:4060`, and `:4063` use `sys_try_send`, store a sent index only on success, and bound the initial cooperative retry by `DISCARD_NS`; subsequent turns retry an owed note without waiting at `:4688` and `:4695`. A failed or slow app therefore cannot hold a blocking channel send; an initial note that misses the bounded window remains owed for later turns.

3. **PASS — app behavior.** Files updates its language via `set_lang` and calls `window.files_mut().set_lang` when a window exists (`userland/neo-worker/src/files_app.rs:366`, `:376`, `:387`, `:390`), then redraws when in front (`:368`). The editor only logs the note (`userland/neo-worker/src/editor_app.rs:280`, `:427`, `:695`, `:698`); its strings remain English, as the follow-up requires.

4. **PASS — test-only feature stays out of product selection.** `userland/neo-init/Cargo.toml:130`, `:131`, and `:134` wire `files-lang-switch-test` only through `files-open-with-boot-test` and label it test-only. The product user build selects `desktop-with-model` (`tools/xtask/src/main.rs:11990`, `:11991`); its explicit feature list begins at `:9833` and ends at `:9861`, and does not include this feature. Default features are empty (`userland/neo-init/Cargo.toml:38`).

5. **PASS — scenario evidence.** The Files scenario requires both English launch notes (`tools/xtask/src/main.rs:27534`, `:27554`), the test language change and Files update (`:27561`, `:27562`), then `FILES lang=es-419`, the Spanish `Archivo` row and Spanish folder-change message (`:27589`, `:27592`, `:27597`). The editor note is asserted at `:27626`.

6. **PASS — no weakened checks found.** The KAT and scenario assertions are additive or retain the same ordering/count checks; the expected Files row/message were updated to Spanish after the newly asserted switch. The diff adds 233 lines and removes 8 across the seven requested files; no kernel files are changed.

Dispatch note: the requested `origin/main:Plans/DISPATCH-2026-12-06-relay-570-arthur-store-followups.md` currently contains the Relay 570 Arthur-store review, not session-language instructions. I followed the session-language diff, branch, and RETURN path stated in the task.
