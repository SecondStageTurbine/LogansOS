// SPDX-License-Identifier: MPL-2.0
//! The xHCI half of halted-endpoint recovery (B-23,
//! `docs/THINK-2026-12-13-usb-halt-recovery.md` §3.3): the operations
//! `halt_logic::run_xhci` sequences, on one claimed device and one of its
//! pipes. A child module of `xhci` (it reaches the device's contexts, its EP0
//! ring and the pipe's ring directly).
//!
//! Every command goes through the command owner and is matched by its TRB's
//! address (§3.5); every wait carries the attempt's two-clock deadline and
//! yields between polls (§3.6). Nothing here runs in an ISR or holds a class
//! lock: the service step took the device and the pipe out of their driver
//! before calling in (§3.2 step 1).

use super::super::halt_logic::{self as hl, Admission, ClearResult, Deadline, EpState};
use super::super::hub_logic;
use super::*;

/// PORTSC Port Link State, bits 8:5 (xHCI §5.4.8); 0 is U0.
const PORTSC_PLS_SHIFT: u32 = 5;

/// One attempt's view of a device and the pipe being recovered.
pub(crate) struct Steps<'a> {
    pub dev: &'a mut ClaimedDevice,
    pub pipe: &'a mut EndpointPipe,
    /// The device's generation when the halt was recorded (H4).
    pub generation: u32,
    pub bound: Bound,
}

impl ClaimedDevice {
    /// The route string below the root port (Slot Context dword 0, bits 19:0).
    fn route_string(&self) -> u32 {
        read_dma_u32(&self.out_ctx, 0) & 0xF_FFFF
    }

    /// The endpoint's state from the Output Device Context.
    fn ep_state_raw(&self, dci: u8) -> u8 {
        let off = (dci as usize) * ctx_stride(self.csz64);
        ring::ep_state(read_dma_u32(&self.out_ctx, off))
    }
}

/// A hub reached through `HUBS` for one request, admitted by the attempt's
/// deadline (§3.6 item 2: the list lock is taken by bounded tries).
struct XhciHub {
    slot: u8,
    bound: Bound,
}

impl hub_logic::HubTransport for XhciHub {
    fn request(&mut self, req: hub_logic::Request, data: &mut [u8]) -> Result<(), &'static str> {
        let mut tries = WAIT_BUDGET.load(Ordering::Acquire);
        let mut hubs = loop {
            if self.bound.passed() {
                return Err("hub list: deadline passed");
            }
            if let Some(g) = HUBS.try_lock() {
                break g;
            }
            tries -= 1;
            if tries == 0 {
                return Err("hub list: busy");
            }
            self.bound.pause();
        };
        let hub = hubs
            .iter_mut()
            .find(|h| h.slot_id == self.slot)
            .ok_or("hub not in the list")?;
        if req.bm_request_type & 0x80 != 0 {
            let len = req.w_length;
            control_in_bound(
                hub.db,
                hub.slot_id,
                &hub.ep0_ring,
                hub.ep0_addr,
                &mut hub.ep0_state,
                req.bm_request_type,
                req.b_request,
                req.w_value,
                req.w_index,
                len,
                hub.data_addr,
                self.bound,
            )?;
            for (i, b) in data.iter_mut().enumerate().take(len as usize) {
                *b = read_dma_u8(&hub.data, i);
            }
            Ok(())
        } else {
            hub.control_no_data_bound(
                req.bm_request_type,
                req.b_request,
                req.w_value,
                req.w_index,
                self.bound,
            )
        }
    }
    fn delay_ms(&mut self, _ms: u64) {}
    fn now_ms(&mut self) -> u64 {
        crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed) * 10
    }
}

impl Steps<'_> {
    fn command(&self, trb: Trb) -> Option<u32> {
        submit_command_bound(trb, self.bound).map(|e| e.completion_code())
    }

    /// Every hub port between the root and the device: connected and enabled
    /// (GET_PORT_STATUS through each hub, H4). A hub that can't be reached
    /// within the deadline makes the answer Unknown, not Gone.
    fn route_ports(&mut self) -> Admission {
        let route = self.dev.route_string();
        let root = self.dev.port;
        let mut depth = 0;
        while depth < 5 && (route >> (4 * depth)) & 0xF != 0 {
            let parent_route = route & ((1u32 << (4 * depth)) - 1);
            let port = ((route >> (4 * depth)) & 0xF) as u8;
            let Some(hub_slot) = HUBS.try_lock().and_then(|hubs| {
                hubs.iter()
                    .find(|h| h.port == root && h.route_string() == parent_route)
                    .map(|h| h.slot_id)
            }) else {
                return Admission::Unknown;
            };
            let mut hub = XhciHub {
                slot: hub_slot,
                bound: self.bound,
            };
            match hub_logic::port_status(&mut hub, port) {
                // PORT_CONNECTION (bit 0) and PORT_ENABLE (bit 1).
                Ok(st) if st.status & 0b11 == 0b11 => {}
                Ok(_) => return Admission::Gone,
                Err(_) => return Admission::Unknown,
            }
            depth += 1;
        }
        Admission::Yes
    }
}

impl hl::XhciSteps for Steps<'_> {
    fn now(&mut self) -> (u64, u64) {
        (
            crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed),
            // SAFETY: RDTSC has no side effects.
            unsafe { core::arch::x86_64::_rdtsc() },
        )
    }

    fn admitted(&mut self) -> Admission {
        if slot_generation(self.dev.slot_id) != self.generation {
            return Admission::Gone;
        }
        let op = VirtAddr::new(OP_BASE.load(Ordering::Acquire));
        if op.as_u64() == 0 {
            return Admission::Gone;
        }
        let sc = portsc(op, self.dev.port);
        let pls = (sc >> PORTSC_PLS_SHIFT) & 0xF;
        if sc & PORTSC_CCS == 0 || sc & PORTSC_PED == 0 || pls != 0 {
            return Admission::Gone;
        }
        if self.dev.route_string() == 0 {
            return Admission::Yes;
        }
        self.route_ports()
    }

    fn ep_state(&mut self) -> EpState {
        EpState::from_raw(self.dev.ep_state_raw(self.pipe.dci))
    }

    fn reset_endpoint(&mut self, _: &Deadline) -> Option<u32> {
        self.command(ring::reset_endpoint_trb(self.dev.slot_id, self.pipe.dci))
    }

    fn stop_endpoint(&mut self, _: &Deadline) -> Option<u32> {
        self.command(ring::stop_endpoint_trb(
            self.dev.slot_id,
            self.pipe.dci,
            false,
        ))
    }

    fn drain_stale(&mut self) {
        // The Reset or Stop completion has been observed, and the xHC posts an
        // endpoint's Transfer Events before the completion of the command that
        // stopped it, which the drain routed in order: every event of the old
        // ring is already in this queue (H12).
        self.pipe.queue.lock().clear();
        self.pipe.epoch.fetch_add(1, Ordering::AcqRel);
    }

    fn empty_ring(&mut self, _: &Deadline) -> Option<u32> {
        // Zero every TRB first, so no old payload TRB still carries a cycle
        // bit the controller could take as new, then the Link TRB, then the
        // producer at index 0, cycle 1.
        for i in 0..RING_TRBS {
            write_trb(
                &self.pipe.ring,
                i,
                Trb {
                    parameter: 0,
                    status: 0,
                    control: 0,
                },
            );
        }
        self.pipe.state = ProducerRing::new(RING_TRBS);
        arm_link_trb(&self.pipe.ring, self.pipe.ring_addr, self.pipe.state.cycle);
        self.command(ring::set_tr_dequeue_trb(
            self.dev.slot_id,
            self.pipe.dci,
            self.pipe.ring_addr.phys(),
            self.pipe.state.cycle,
        ))
    }

    fn clear_halt(&mut self, _: &Deadline) -> ClearResult {
        let dci = self.pipe.dci;
        let ep_addr = (u16::from(dci) >> 1) | (u16::from(dci & 1) << 7);
        match self
            .dev
            .control_no_data_bound(0x02, 0x01, 0x0000, ep_addr, self.bound)
        {
            Ok(()) => ClearResult::Ok,
            Err("control stalled") => {
                super::super::halt::CLEAR_STALLED.fetch_add(1, Ordering::Relaxed);
                ClearResult::Ep0Stalled
            }
            Err(_) => ClearResult::Failed,
        }
    }

    fn repair_ep0(&mut self, _: &Deadline) -> bool {
        let slot = self.dev.slot_id;
        // A protocol STALL on the status stage halts EP0 on the host side.
        if self.dev.ep_state_raw(1) == ring::EP_STATE_HALTED
            && self.command(ring::reset_endpoint_trb(slot, 1)) != Some(1)
        {
            return false;
        }
        if self.dev.ep_state_raw(1) != ring::EP_STATE_STOPPED {
            return false;
        }
        // The same barrier as a data pipe (H10): the Reset completion has been
        // observed, so every EP0 event of the old ring is in PENDING. Drop
        // them, then restart the ring empty.
        PENDING.lock().retain(|t| !ep0_event(slot)(t));
        for i in 0..RING_TRBS {
            write_trb(
                &self.dev.ep0_ring,
                i,
                Trb {
                    parameter: 0,
                    status: 0,
                    control: 0,
                },
            );
        }
        self.dev.ep0_state = ProducerRing::new(RING_TRBS);
        arm_link_trb(
            &self.dev.ep0_ring,
            self.dev.ep0_addr,
            self.dev.ep0_state.cycle,
        );
        self.command(ring::set_tr_dequeue_trb(
            slot,
            1,
            self.dev.ep0_addr.phys(),
            self.dev.ep0_state.cycle,
        )) == Some(1)
    }

    fn clear_tt(&mut self, _: &Deadline) -> bool {
        let (address, tt) = self.dev.link();
        let Some((hub_slot, _hub_port)) = tt else {
            return true;
        };
        let dci = self.pipe.dci;
        let (values, n) = hub_logic::tt_clear_values(address, dci >> 1, false, dci & 1 == 1);
        hub_logic::clear_tt_all(
            &mut XhciHub {
                slot: hub_slot,
                bound: self.bound,
            },
            &values[..n],
        )
    }
}

/// Whether this pipe is reached through a transaction translator (a full- or
/// low-speed device behind a high-speed hub).
pub(crate) fn split(dev: &ClaimedDevice) -> bool {
    dev.link().1.is_some()
}

/// Run one hard-path attempt on `pipe` (§3.3, xHCI).
pub(crate) fn attempt(
    dev: &mut ClaimedDevice,
    pipe: &mut EndpointPipe,
    generation: u32,
    deadline: &Deadline,
    series_reset: &mut bool,
    tt: bool,
) -> hl::Outcome {
    let mut steps = Steps {
        dev,
        pipe,
        generation,
        bound: Bound::recovery(deadline),
    };
    hl::run_xhci(&mut steps, deadline, series_reset, tt)
}

/// The pipe's DCI and stale-event count, for the log lines.
pub(crate) fn pipe_ids(pipe: &EndpointPipe) -> (u8, u8, u64) {
    (pipe.slot_id, pipe.dci, pipe.stale)
}
