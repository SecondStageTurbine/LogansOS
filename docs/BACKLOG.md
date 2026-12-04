<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Backlog: wanted, not started

Things J.c. wants the OS to have that no seat is working on yet. `docs/OPEN-THREADS.md` holds work that is open;
this file holds what comes before that. When an item starts, it gets an OT number there and its row here is
marked "opened as OT-n" (rows are kept, not deleted, so the history stays).

**To add an item:** one row, in plain words: what the owner gets, what it needs first, and who asked and when.
**To start an item:** the PM opens a thread, usually with a research relay first (the prior-art survey rule).

| # | What the owner gets | Needs first | Asked | State |
|---|---|---|---|---|
| B-1 | **Mail built into the OS.** A plain, fast mail view on the home screen, and Arthur can read what's new and draft or send a reply when asked. | The browser's network stack and the vault (for account credentials); a rule for granting a program network access to one service; the hybrid TLS rung (OT-129) for the connection. Fetched content is untrusted and is drawn as such. | J.c., 2026-12-04 | Not started |
| B-2 | **News and feeds built into the OS.** A feed panel from open formats (RSS/Atom first; ActivityPub and Matrix were named as later candidates), with no web page around it. | The same network-grant rule as B-1; a feed parser chosen by the prior-art survey; the docked side panel from the interface ladder. | J.c., 2026-12-04 | Not started |
| B-3 | **A read-only system that updates as a whole and can roll back.** The system image can't be changed in place; an update swaps it and the old one stays bootable. | The update design exists (`docs/THINK-2026-07-10-ot51-update-rollback-model.md`); signed admission from OT-129 (rungs 2a and 2b). | J.c., 2026-12-04 (from the "what would it be like" discussion) | Not started; OT-129 rung 2 is its first dependency |
| B-4 | **An IOMMU driver for AMD machines (AMD-Vi).** Full device isolation on modern AMD hardware; today only Intel's is driven, so an AMD machine that has one is refused for DMA-capable drivers such as audio. | A test machine (the research names the ThinkPad T14 Gen 1 AMD); the Intel driver's design as the model. | PM, 2026-12-04 | Not started |
| B-5 | **A second Intel test laptop with a working IOMMU and a debug channel.** The research's pick is a ThinkPad T480 with a vPro processor. | J.c. buys it (his decision); then a bring-up dispatch like the Lenovo's. | J.c. asked for the research, 2026-12-04 | Research done; not bought |
| B-6 | **Sounds for the interface.** Short generated sounds for real events and transitions. | Audio output (OT-126, Seat O). Already placed in the interface ladder at I4. | J.c.'s mock-up, 2026-12-04 | In the ladder; not started |
| B-7 | **A full-screen mode that hands the machine to one activity** (a game, later an immersive headset), keeping a thin system-drawn edge. | The interface's I1; a full GPU driver for anything beyond 2D. Headsets are far off. | J.c.'s mock-up, 2026-12-04 | In the ladder as "focus mode"; headsets not started |
| B-8 | **Post-quantum Wi-Fi, web certificates and firmware boot.** | Standards and hardware that don't exist in the field yet (OT-129's watch list). | OT-129 research, 2026-12-04 | Waiting on the outside world |
