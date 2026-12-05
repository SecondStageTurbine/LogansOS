<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# RETURN 543 — #187 paint-bounds re-check (Atlas)

Dispatch: `Plans/DISPATCH-2026-12-05-relays-537-538-pr187-pr188.md`, section 537; narrow follow-up to relay 541's remaining OPEN item in `Plans/RETURN-2026-12-05-pr187-recheck-atlas.md`. RETURN branch/path follow relay 543's explicit instructions.

Reviewed source at `69facec6ab701803d7eb0bfd81599a9766145a4b` (`claude/ot127-i3-presence`). All source line references below are at that head.

**Relay-541 paint clip/stride/buffer extent and rectangle endpoints — CLOSED / PASS. No remaining OPEN item in this narrow re-check.**

- **Paint bounds — CLOSED.** `userland/neo-atrium/src/presence.rs:254` computes each buffer's whole-row count using checked division; a zero stride yields zero rows. `:255-261` intersects the caller's clip with width `min(stride, room_stride)` and height `min(dst.len()/stride, room.len()/room_stride)`. Empty buffers, zero strides, strides larger than their buffers, and wholly off-screen clips therefore paint nothing. Partial trailing rows are deliberately excluded, as documented at `:235-236`.
- **Index arithmetic — PASS.** For either buffer with nonzero stride `s` and length `L`, every visited pixel satisfies `x < s` and `y < floor(L/s)`. Consequently `y*s+x < floor(L/s)*s <= L`, proving both that the multiplication/addition cannot overflow and that the reads/writes at `userland/neo-atrium/src/presence.rs:264,277` are in bounds. Both strides constrain the same clip independently, so a narrower room cannot be indexed using the destination's width.
- **Rectangle endpoints — CLOSED.** `userland/neo-atrium/src/layout.rs:23-33` uses saturating addition for `right()` and `bottom()`, and `contains()` uses those endpoints. `:40-48` intersects using ordered endpoints and only subtracts after establishing positive dimensions. Extreme clips and glass rectangles cannot wrap or panic through these operations; ordinary representable rectangles retain their half-open behavior.
- **Former concrete failures — CLOSED.** The one-pixel buffers with strides 1 and clip `Rect::new(1, 0, 1, 1)` now produce an empty intersection; an empty destination with a one-pixel room and clip `Rect::new(0, 0, 1, 1)` also produces an empty intersection. Neither reaches indexing. Regression coverage is at `userland/neo-atrium/src/presence_tests.rs:323-377`; oversized-clip equivalence and endpoint saturation are at `:382-400`.
- **Nothing weakened — PASS within scope.** The reviewed correction changes only `layout.rs`, `presence.rs`, and `presence_tests.rs`; it retains the earlier assertions and adds three tests. Earlier closed arithmetic findings and other relay-537 verdicts are not reopened.

Validation on a detached worktree at the reviewed head:

- `cargo test -p neo-atrium --lib presence_tests`: 18 passed, 0 failed, 1 preview ignored.
- A temporary additional unit test swept 25,600 combinations: each buffer length 0 through 9; each stride in `{0,1,2,3,4,7,9,usize::MAX}`; oversized, offset, empty, and overflowing-endpoint clips; the original extreme shape; FULL light. It checked that exactly the permitted destination pixels changed and all others remained untouched. The sweep passed without panics; the combined run had 19 passed, 0 failed, 1 preview ignored. This review-only test is not included in the RETURN commit.
