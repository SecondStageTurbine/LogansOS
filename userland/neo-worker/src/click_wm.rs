// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3b (`script_click_smoke`): the stand-in WM
//! (docs/THINK-2026-12-04-ot61-s3-render-loop.md §3 D1).
//!
//! The kernel spawns this role twice.
//!
//! - **With no handles** (the negative leg, first): it makes a focus of its
//!   own and its activator, then tries the two input-system calls. Activating
//!   the focus and claiming the pointer route must both be `EPERM`
//!   (`caller_holds_input_system`): without the grant, no process can route
//!   input. It logs `CLICKWM no-grant` with both results and exits 0 only if
//!   both were refused.
//! - **With its channel (Handle 0) and the input-system grant (Handle 1)**:
//!   the WM for one window, the probe's 800 x 600 surface at the screen's
//!   origin. It receives the probe's ACTIVATE-only activator by grant,
//!   activates it, claims the pointer route and starts the cursor at the
//!   surface's origin (the WM owns the cursor). Then it logs
//!   `CLICKWM route live`, which xtask's HMP script waits for, and forwards
//!   every pointer record to the activator exactly once, at the cursor's
//!   surface-local point, logging each. The press's record is forwarded a
//!   second time, which must be `EALREADY` (a record forwards once, N3).
//!   After the release that ends the click it waits for the probe to close
//!   the channel, then exits 0.
//!
//! The product never gives a content process the input system: here, as in
//! the product, the content process (the probe) holds only its focus.

use alloc::format;

use libneo::handle_info::HandleKind;

use libneo::{
    ATRIUM_FOCUS_ACTIVATE, CLOCK_MONOTONIC, CapRights, EAGAIN, EALREADY, EPERM, Handle,
    INPUT_EVENT_POINTER_REC, INPUT_EVENT_V1_LEN, POINTER_ROUTE_EXPIRED, POINTER_WHEEL, meta_rights,
    sys_clock_gettime, sys_handle_info, sys_input_focus_activate, sys_input_focus_create,
    sys_input_focus_mint_activator, sys_input_focus_recv, sys_input_pointer_claim,
    sys_input_pointer_forward, sys_recv, sys_recv_grant, sys_sched_yield, sys_write,
};

const CHANNEL: Handle = Handle(0);
/// The probe's surface, at the screen's origin.
const SURFACE_W: i32 = 800;
const SURFACE_H: i32 = 600;
/// How long the click may take to arrive once the route is live.
const CLICK_BOUND_NS: u64 = 60_000_000_000;

fn log(s: &str) {
    let _ = sys_write(1, s.as_ptr(), s.len());
}

fn now_ns() -> u64 {
    sys_clock_gettime(CLOCK_MONOTONIC).unwrap_or(0)
}

pub fn run() -> i32 {
    // A process spawned with no handles has nothing in slot 0. Reading the
    // slot's record touches no channel.
    match sys_handle_info(CHANNEL.0) {
        Ok(info) if info.kind == HandleKind::Channel => wm(),
        Ok(_) => {
            log("CLICKWM FAIL slot 0 is not a channel\n");
            10
        }
        Err(_) => no_grant(),
    }
}

/// The negative leg: both input-system calls are refused without the grant.
fn no_grant() -> i32 {
    let activate = match sys_input_focus_create() {
        Ok(focus) => match sys_input_focus_mint_activator(focus) {
            Ok(activator) => sys_input_focus_activate(activator),
            Err(e) => {
                log(&format!("CLICKWM no-grant mint_activator failed {e}\n"));
                return 2;
            }
        },
        Err(e) => {
            log(&format!("CLICKWM no-grant focus_create failed {e}\n"));
            return 2;
        }
    };
    let claim = match sys_input_pointer_claim(false) {
        Ok(_) => 0,
        Err(e) => e,
    };
    log(&format!(
        "CLICKWM no-grant activate={activate} claim={claim} want={EPERM}\n"
    ));
    if activate == EPERM && claim == EPERM {
        0
    } else {
        1
    }
}

/// The stand-in WM for the probe's one window.
fn wm() -> i32 {
    let activator = match sys_recv_grant(
        CHANNEL,
        CapRights::new(meta_rights::USE, ATRIUM_FOCUS_ACTIVATE),
    ) {
        Ok(h) => h,
        Err(e) => {
            log(&format!("CLICKWM FAIL recv_grant {e}\n"));
            return 3;
        }
    };
    log(&format!(
        "CLICKWM activator received handle={}\n",
        activator.0
    ));
    let activated = sys_input_focus_activate(activator);
    log(&format!("CLICKWM activate={activated}\n"));
    if activated != 0 {
        return 4;
    }
    let route = match sys_input_pointer_claim(false) {
        Ok(route) => route,
        Err(e) => {
            log(&format!("CLICKWM FAIL pointer claim {e}\n"));
            return 5;
        }
    };
    let (mut x, mut y) = (0i32, 0i32);
    log(&format!(
        "CLICKWM route live cursor={x},{y} surface={SURFACE_W}x{SURFACE_H}\n"
    ));

    let deadline = now_ns() + CLICK_BOUND_NS;
    let mut pressed = false;
    let mut records = 0u32;
    let mut event = [0u8; INPUT_EVENT_V1_LEN];
    loop {
        match sys_input_focus_recv(route, &mut event) {
            0 => {}
            EAGAIN => {
                if now_ns() > deadline {
                    log(&format!(
                        "CLICKWM FAIL no click within 60 s records={records}\n"
                    ));
                    return 6;
                }
                sys_sched_yield();
                continue;
            }
            e => {
                log(&format!("CLICKWM FAIL route recv {e}\n"));
                return 7;
            }
        }
        if event[0] != INPUT_EVENT_POINTER_REC {
            continue;
        }
        let flags = event[1];
        let tag = u16::from_le_bytes([event[2], event[3]]);
        if flags & POINTER_ROUTE_EXPIRED != 0 {
            log("CLICKWM FAIL route expired\n");
            return 8;
        }
        records += 1;
        if flags & POINTER_WHEEL != 0 {
            let r = sys_input_pointer_forward(route, tag, None, 0, 0);
            log(&format!("CLICKWM record tag={tag} wheel dropped={r}\n"));
            continue;
        }
        let dx = i16::from_le_bytes([event[4], event[5]]) as i32;
        let dy = i16::from_le_bytes([event[6], event[7]]) as i32;
        x = (x + dx).clamp(0, SURFACE_W - 1);
        y = (y + dy).clamp(0, SURFACE_H - 1);
        let buttons = flags & 0x1f;
        let r = sys_input_pointer_forward(route, tag, Some(activator), x, y);
        log(&format!(
            "CLICKWM record tag={tag} buttons={buttons} delta={dx},{dy} at={x},{y} forward={r}\n"
        ));
        if r != 0 {
            return 9;
        }
        if buttons != 0 && !pressed {
            // N3: a record forwards once. The press's tag again must be
            // refused, so a WM can't double a click (`forward_record`).
            let again = sys_input_pointer_forward(route, tag, Some(activator), x, y);
            log(&format!(
                "CLICKWM replay tag={tag} forward={again} want={EALREADY}\n"
            ));
            if again != EALREADY {
                return 11;
            }
        }
        if buttons != 0 {
            pressed = true;
        } else if pressed {
            break;
        }
    }
    log(&format!("CLICKWM click forwarded records={records}\n"));

    // The probe closes the channel when it exits; until then its focus stays
    // the live route.
    let mut byte = [0u8; 1];
    let end = sys_recv(CHANNEL, &mut byte);
    log(&format!("CLICKWM channel closed recv={end}\n"));
    0
}
