<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# Audit: ordered serial checks that mix processes (2026-12-07)

Read-only, by Seat D, for the PM. Nothing was changed or run. Tree: `origin/main` `f17396a4e`. Line numbers are
from that tree. "xtask" is `tools/xtask/src/main.rs`, "WM" is `userland/neo-init/src/desktop_session.rs`, "Arthur" is
`userland/neo-arthur/src/main.rs`, "probe" is `userland/neo-worker/src/probe_app.rs`.

## The question

`require_serial_sequence` requires its lines in serial order. Every process writes to the same serial port, so when
line X (process P) is required before line Y (process Q), the order holds only if P prints X before the call that
lets Q print Y. Seat L's fix for `desktop_pointer_boot` (`claude/desktop-pointer-order-check` @ `0dff4df3a`) is the
pattern: one sequence per process, and the processes tied by content.

## Two facts that settle most rows

- **The harness waits for its prompt.** Each HID step sends its keys only after the step's prompt line has appeared
  in new serial output (xtask `20097-20157`, `script_command_for_seen` at `20263`; the seen bytes are cleared after
  each step, so a prompt can't match an older copy). A line Y that needs those keys can't come before the prompt.
- **Keys skip the WM.** The client in front reads keys straight from its kernel focus route
  (`sys_input_focus_recv`, probe `263`). Once the route is moved, the WM isn't in the key's path.

## RACE rows

Seven of the PM's 23 entries race, in six distinct sequences: `desktop_idle_parks` and `desktop_idle_spins` share one
block (R1). `desktop_full_boot`'s one sequence has two races (R3, R4). Each race has the same shape: one side prints
after the call that lets the other side print.

| # | Scenario (sequence) | Line X → line Y | Why it races |
|---|---|---|---|
| R1 | `desktop_idle_parks` and `desktop_idle_spins` (the shared block at xtask `25463`, with `desktop_home_boot`, `desktop_icons_boot`, `desktop_pointer_boot`, `desktop_resize_boot`) | Arthur `DESKTOP arthur yield focus=home held=true` → WM `DESKTOP view switch=hold stale_pixels=0` (xtask `25500-25501`) | Arthur prints the yield after `surface.yield_focus()` returns (Arthur `1614-1617`; the same at `1562-1565`). The WM sends the yield's reply (WM `3408`, `send_reply(.., OP_YIELD_FOCUS, ..)`), settles the owed reply, then runs `home::hold`, which prints `view switch=hold` (`log_stale`, WM `8953`). Neither waits for the other after the reply. |
| R2 | `desktop_intro_boot` (xtask `26361`) | Arthur `yield focus=home held=true` → WM `DESKTOP view switch=hold residue_pixels=0` (xtask `26387-26389`) | As R1. The WM's line is `log_residue(.., b"hold")`, WM `8956`. |
| R3 | `desktop_full_boot` (xtask `25836`) | Arthur `yield focus=home held=true` → WM `DESKTOP home hold client=arthur focus=wm-home` (xtask `25854-25855`) | As R1. The WM prints at the end of `hold()`, WM `8963`. |
| R4 | `desktop_full_boot` (xtask `25836`) | WM `DESKTOP pointer forward client=arthur phase=down local=564,264` → Arthur `DESKTOP arthur pointer buttons=1 phase=1 local=564,264` (xtask `25874-25875`) | Seat L's race, which their branch fixes only in `desktop_pointer_boot` and `desktop_resize_boot`. The WM logs after `sys_input_pointer_forward` returns (WM `10131`, then `log_forward` at `10134`). |
| R5 | `arthur_compositor` (xtask `26536`) | WM `SHOWCASE greeting composited surface=arthur ...` → Arthur `SHOWCASE memory stage=surface_resident` (xtask `26548`) | Both print after the same rendezvous: the compositor logs after `recv_control(.., b'G')` returns (`userland/neo-init/src/arthur_compositor.rs:212-215`). Arthur logs after `sys_send(CONVERSATION, ready)` returns (Arthur `661-665`). |
| R6 | `desktop_apps_arthur_yield_hang_boot` (xtask `25191`) | WM `DESKTOP apps front client=1 via=arthur-failed` → probe `PROBEAPP key code=4 count=1` (xtask `25205-25206`) | The harness types `a` when it sees `DESKTOP apps arthur failed code=24` (step at xtask `1605`). The WM prints that line (WM `4656`), then `fall_back` → `switch` moves the route to the probe, runs the K/D discard and presents. Only then does it print `front client=1 via=arthur-failed` (WM `6238`). There are two failure modes. If `a` reaches the probe after its discard, the probe prints `PROBEAPP key` (probe `268`) before the WM's `front` line. If `a` arrives before the route moves, or during the discard (probe `227-230`), the key is lost and `PROBEAPP key` never comes. |
| R7 | `desktop_windows_arthur_hang_boot` (xtask `25130`) | WM `DESKTOP windows removed client=0 n=0` → probe `PROBEAPP key code=4 count=1` (xtask `25140-25141`) | The harness types `a` on `DESKTOP apps arthur failed code=24` (step at xtask `1588`). The WM prints that line in `contain_arthur` (WM `4655-4666`) before `scene.win_remove(ARTHUR)` (WM `4671`), which prints `removed` (`log(index, b"removed", 0)`, WM `12302`). The probe was already in front (`front client=1 via=launch`, and `fall_back` runs only if Arthur was in front), so `a` goes straight to it. If the WM is held between those two prints, `PROBEAPP key` comes first. The window is narrow. |

The same yield → hold race, outside the 23: the Lens block (xtask `25660`: `desktop_lens_boot`,
`desktop_lens_pointer_boot`, `desktop_lens_fault_boot`, `desktop_motion_boot`, `desktop_motion_rm_boot`) requires Arthur
`yield focus=home held=true` before WM `home hold client=arthur` at xtask `25703-25704` and again at `25731-25732`.

## UNSURE rows (ordered by a timer, not by the code)

| Scenario | Line X → line Y | Note |
|---|---|---|
| `desktop_apps_flood_boot` (xtask `25094`) | WM `DESKTOP apps front client=0 via=sak-tab` → Arthur `flood done commits=` | No call ties them. Arthur prints `flood done` when a 10 s timer from his launch reply runs out (Arthur `1759-1790`), so the order holds only if the key and Super+Tab chain finish inside 10 s. That is the property the test means to check, but nothing guarantees the order under extreme load. |
| `desktop_apps_arthur_hang_boot` (xtask `25150`) and `desktop_apps_arthur_yield_hang_boot` | Arthur `DESKTOP arthur hanging reply=never-received` (or `yield=`) → WM `DESKTOP apps client hung client=0` | A race in principle: Arthur prints after the send that starts the WM's reply clock (`showcase_surface.rs:685-700`). The WM declares him hung only `REPLY_NS` = 5 s later (WM `4281`), so a flip needs Arthur's one write held off for more than 5 s. Low risk. |

## SAFE rows

| Scenario | xtask | Cross-process boundaries, and why each holds |
|---|---|---|
| `desktop_session_boot` | `24627` | `session ready` → Arthur keystrokes: harness-gated (prompt at xtask `517`). Arthur `line=hello desktop` (Arthur `1343`) is printed before `commit_answer` (`1549`). The WM's `answer composited` prints when the commit arrives (WM `3062`). |
| `desktop_glass_boot` | `24678` | As `desktop_session_boot`. `perf build_cycles` and `reblurs_during_typing` are both WM lines (WM `7565`, `7846`). Labels and readback are kernel lines, printed after init exits. |
| `desktop_clock_boot` | `26476` | `rtc: realtime confirmed` is printed by the kernel inside the WM's `sys_clock_confirm_realtime` (`kernel/src/rtc.rs:93`), and the WM logs after it returns (WM `11857-11860`). WM `home intent submitted` (WM `8735`) is printed before the intent is sent. Arthur `turn path=no-model` (Arthur `1502`) is printed before its commit and exit, and the WM's `return_home` follows his exit. |
| `setup_menu_keys` | `26109` | The SETTINGS, setup and keyboard lines are all the WM's. Arthur's line is typed only after later harness steps (xtask `2715-2720`). `session end` follows Arthur's exit, after the `q` step (`2730`). |
| `setup_menu_keys_us` | `26180` | Arthur's `@` is gated on `answer composited round=1` (xtask `2753`). `session end` follows his exit. |
| `desktop_apps_flood_boot` | `25094` | `front client=1 via=launch` (WM `6238`, after the discard) → `PROBEAPP key code=5`: keys gated on that line (xtask `1266`). `PROBEAPP key` → `front client=0 via=sak-tab`: Super+Tab gated (xtask `1267`). The sak-tab → `flood done` boundary is UNSURE (above). |
| `desktop_apps_arthur_hang_boot` | `25150` | `front client=1 via=launch` is printed inside `apps::open` before Arthur's launch reply (WM `6966`). Arthur hangs only after `launch()` returns (Arthur `1679-1688`). `client hung` (WM `4496`/`4820`) is printed before `sys_kill` (WM `4651`). The kernel's `via sys_kill` line is printed inside the kill, and `arthur failed` after the reap. `arthur failed` is the harness's own prompt for `a`, and the probe was already in front, which makes this sequence safe where R7 isn't. `PROBEAPP key` (probe `268`) is printed before the probe exits 7, and the WM releases it at the reap (WM `6429`). |
| `desktop_apps_reuse_boot` | `25060` | `b` is gated on `DESKTOP park set c1g2` (xtask `1259`), which the session loop prints (WM `2972`) only after `open` → `switch` has printed `front`. The probe prints before it exits, and the WM logs `client-ended` after. `again` is gated on the second `client ended` (xtask `1260`). |
| `desktop_apps_grab_boot` | `25248` | `a` is gated on the second `pointer forward` (xtask `1568`). The probe prints before it exits. `\x04again` is gated on `grab consumed` (xtask `1570-1573`). |
| `desktop_apps_fault_boot` (shared with `desktop_apps_boot`) | `25325` | WM `launchcap minted` (WM `6909`) is printed before the serve loop, which must answer Arthur's commit before `answer composited round=1` can gate his keys (xtask `1167`). Arthur's `line=open probe app` (Arthur `1343`) is printed before his launch request. `a` is gated on `front client=1 via=launch` (xtask `1170`). `again` is gated on `front client=0 via=client-ended` (xtask `1171`). |
| `desktop_windows_drag_death_boot` | `25216` | `a` is gated on `grab consumed` (xtask `1537-1540`). The probe prints before it exits, and the WM removes its window on the client-ended path (WM `6363` → `12302`). `\x04again\n` is gated on a fresh `pointer forward` (xtask `1548-1551`), and Arthur needs that `\n` to print `line=`. |
| `desktop_editor_boot`, sequence A | `29292` | Through `require_editor_pass` (xtask `29268`), with the same order logic. `launchcap minted` is printed before the serve loop. Arthur's `line=open editor` (Arthur `1343`) is printed before `surface.launch`, which makes the WM spawn the editor. Every later `open editor` and `again` is gated on `DESKTOP apps client ended client=4` (xtask `1049`, used at `867`, `893`, `899`). |
| `desktop_editor_boot`, sequence B | `29340` | Every `DESKTOP editor launch n=` line is the WM's (`desktop_session/editor_launch.rs:159`). |
| `desktop_editor_boot`, sequence C | `29352` | Every line is an editor process's, one process per launch. Launch N's `EDIT exit` (`userland/neo-worker/src/editor_app.rs:380`) is printed before its `sys_exit`. The WM logs `client ended` after the reap, and the next launch is typed only on that line. |
| `pipe_stdio` | `24504` | neo-init's legs run in order (`userland/neo-init/src/pipe_stdio_test.rs:524-533`). `refusals` prints (`366`) before `leg_info` spawns the one serial-printing probe (about `405`). neo-init `sys_wait`s that probe before printing `info` (`412`), and the probe prints before it returns (`userland/neo-worker/src/stdio_probe.rs:58-68`). |

## Counting against the PM's 23

`desktop_idle_parks (2)`: this tree has one `require_serial_sequence` for it, the shared block at xtask `25463` (R1).
Its other check, `require_desktop_idle_window` (xtask `24704` → `28053`), reads one line's fields, not an order.
Every other count matches: three for the editor, and one each for the rest.

## How this was done

Three read-only passes, each over a third of the list, traced every cross-process boundary from xtask to the print
sites. I then checked every RACE row against the code myself: the print sites and triggering calls named above,
read at those lines. The SAFE rows rest on those passes. Where a SAFE verdict rests on the harness gating its keys,
the gating step is named, so a re-check can start there.
