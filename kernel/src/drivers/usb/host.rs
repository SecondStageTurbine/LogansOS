// SPDX-License-Identifier: MPL-2.0
//! The host-controller-neutral seam the USB class drivers program against
//! (OT-123 Phase 2 item 4, slice E0; design in
//! `docs/THINK-2026-12-04-ehci-80e3.md` §3).
//!
//! Until E0 the class drivers (`hid_keyboard`, `hid_mouse`, `msc`, `cdc_ecm`)
//! took [`xhci::ClaimedDevice`] and [`xhci::EndpointPipe`] directly and read
//! raw xHCI Transfer Event TRBs. EHCI (slice E1) has queue heads and qTDs, not
//! TRBs and device-context indices, so the drivers now see:
//!
//! - [`Claimed`]: the claimed device, with EP0 control transfers, endpoint
//!   configuration and the bulk-endpoint recovery steps `msc` uses;
//! - [`Pipe`]: one configured bulk or interrupt endpoint, with `submit` and a
//!   drain of [`Completion`]s;
//! - [`poll_events`]: service every host controller's event source.
//!
//! Both are enums, not trait objects, so the hot paths stay monomorphic. Today
//! each has one variant, `Xhci`, and every method is a direct call into the
//! xHCI driver: the class drivers' behaviour is exactly the previous code's
//! (the E0 kill-switch, proved by the unchanged USB scenarios). E1 adds an
//! `Ehci` variant behind the `usb-ehci` feature.
//!
//! **The completion vocabulary.** A [`Completion`] carries the transfer's
//! ring slot, its residue (bytes not transferred) and a completion code
//! numbered as xHCI §6.4.5 numbers them ([`CC_SUCCESS`], [`CC_SHORT_PACKET`],
//! [`CC_STALL`], …). That numbering is the neutral set: the class drivers and
//! `msc_logic` already compare against it, and the EHCI arm maps the qTD
//! token's status bits onto the same codes.
//!
//! I-14: this module adds no lock, no ISR path and no DMA. Every DMA address
//! still reaches the controller as a `FencedDmaAddr` (I-14(c1)).

extern crate alloc;

use alloc::vec::Vec;

use super::xhci;
use crate::drivers::dma_arena::FencedDmaAddr;

/// Completion code: the transfer succeeded (xHCI §6.4.5 code 1).
pub const CC_SUCCESS: u32 = 1;
/// Completion code: a short packet ended the transfer (code 13). Normal for
/// interrupt and bulk IN; the residue gives the shortfall.
pub const CC_SHORT_PACKET: u32 = 13;
/// Completion code: the endpoint returned STALL (code 6).
#[allow(dead_code)] // E1: the EHCI arm maps qTD Halted-without-error onto it
pub const CC_STALL: u32 = 6;

/// The most transfers one pipe can have in flight: the size of a class
/// driver's slot-to-buffer table. Every host's pipe returns slots below it.
pub const SLOT_TABLE: usize = xhci::RING_TABLE;

/// One finished transfer on a [`Pipe`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    /// The slot [`Pipe::submit`] returned for this transfer, or `None` if the
    /// controller reported a transfer this pipe does not own (dropped by
    /// every class driver, as before).
    pub index: Option<usize>,
    /// The completion code, in the neutral (xHCI §6.4.5) numbering.
    pub code: u32,
    /// Bytes of the posted length that were NOT transferred.
    pub residue: u32,
}

/// A device's place on the bus: what a host controller needs to build its
/// endpoints (review 485). `address` is its USB device address; `speed` its
/// speed; `tt` the transaction translator a full/low-speed device behind a
/// high-speed hub is reached through.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub address: u8,
    pub speed: super::UsbSpeed,
    pub tt: Option<TtPort>,
}

/// A transaction translator: its hub and the hub's downstream port. `hub`
/// names the hub as its controller does: its USB address on EHCI, its slot
/// id on xHCI (which keeps the TT in the Slot Context itself).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TtPort {
    pub hub: u8,
    pub port: u8,
}

/// A claimed device: handed to exactly one class driver by the offer, and
/// owned by it for the device's lifetime.
pub enum Claimed {
    Xhci(xhci::ClaimedDevice),
    #[cfg(feature = "usb-ehci")]
    Ehci(super::ehci::Device),
}

/// One configured bulk or interrupt endpoint, owned by its class driver.
pub enum Pipe {
    Xhci(xhci::EndpointPipe),
    #[cfg(feature = "usb-ehci")]
    Ehci(super::ehci::Pipe),
}

/// The completions one [`Pipe::completions`] call drained, in order.
pub enum Completions {
    Xhci(xhci::Completions),
    #[cfg(feature = "usb-ehci")]
    Ehci(alloc::vec::IntoIter<Completion>),
}

impl Iterator for Completions {
    type Item = Completion;

    fn next(&mut self) -> Option<Completion> {
        match self {
            Completions::Xhci(c) => c.next(),
            #[cfg(feature = "usb-ehci")]
            Completions::Ehci(c) => c.next(),
        }
    }
}

/// Service every host controller's event source (process context): routes
/// finished transfers to their pipes' completion queues.
pub fn poll_events() {
    xhci::poll_events();
}

/// [`poll_events`] in up to `passes` bounded passes, stopping at the first
/// that leaves the event ring empty.
pub fn poll_events_passes(passes: usize) {
    xhci::poll_events_passes(passes);
}

impl Claimed {
    /// The xHCI device behind this claim, if it is one (xHCI-only callers:
    /// `mt7601u`, the flood-gate route).
    pub fn as_xhci(&self) -> Option<&xhci::ClaimedDevice> {
        match self {
            Claimed::Xhci(c) => Some(c),
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(_) => None,
        }
    }

    /// Take the xHCI device back out of the claim (the enumeration path's
    /// teardown, and `mt7601u`'s bind), or return the claim unchanged.
    // clippy-bank: oversized ClaimedDevice errors are a CB-4 USB error-type refactor.
    #[allow(clippy::result_large_err)]
    pub fn into_xhci(self) -> Result<xhci::ClaimedDevice, Claimed> {
        match self {
            Claimed::Xhci(c) => Ok(c),
            #[cfg(feature = "usb-ehci")]
            other @ Claimed::Ehci(_) => Err(other),
        }
    }

    pub fn control_read(
        &mut self,
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
        len: u16,
        out: &mut [u8],
    ) -> Result<(), &'static str> {
        match self {
            Claimed::Xhci(c) => {
                c.control_read(bm_request_type, b_request, w_value, w_index, len, out)
            }
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(c) => {
                c.control_read(bm_request_type, b_request, w_value, w_index, len, out)
            }
        }
    }

    pub fn control_no_data(
        &mut self,
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
    ) -> Result<(), &'static str> {
        match self {
            Claimed::Xhci(c) => c.control_no_data(bm_request_type, b_request, w_value, w_index),
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(c) => c.control_no_data(bm_request_type, b_request, w_value, w_index),
        }
    }

    #[cfg(feature = "usb-storage")]
    pub fn control_no_data_until(
        &mut self,
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
        until: Option<u64>,
    ) -> Result<(), &'static str> {
        match self {
            Claimed::Xhci(c) => {
                c.control_no_data_until(bm_request_type, b_request, w_value, w_index, until)
            }
            // EHCI control transfers carry their own bound (CONTROL_TIMEOUT_MS).
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(c) => c.control_no_data(bm_request_type, b_request, w_value, w_index),
        }
    }

    pub fn control_write(
        &mut self,
        bm_request_type: u8,
        b_request: u8,
        w_value: u16,
        w_index: u16,
        data: &[u8],
    ) -> Result<(), &'static str> {
        match self {
            Claimed::Xhci(c) => c.control_write(bm_request_type, b_request, w_value, w_index, data),
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(c) => c.control_write(bm_request_type, b_request, w_value, w_index, data),
        }
    }

    pub fn read_string(&mut self, index: u8, out: &mut [u8; 64]) -> Result<(), &'static str> {
        match self {
            Claimed::Xhci(c) => c.read_string(index, out),
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(c) => c.read_string(index, out),
        }
    }

    /// Open one pipe per requested endpoint, in order.
    pub fn configure_endpoints(
        &mut self,
        endpoints: &[super::UsbEndpoint],
    ) -> Result<Vec<Pipe>, &'static str> {
        match self {
            Claimed::Xhci(c) => Ok(c
                .configure_endpoints(endpoints)?
                .into_iter()
                .map(Pipe::Xhci)
                .collect()),
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(c) => Ok(c
                .configure_endpoints(endpoints)?
                .into_iter()
                .map(Pipe::Ehci)
                .collect()),
        }
    }

    /// Clear a halted bulk endpoint on both sides, controller-neutral (review
    /// 485): whatever the host controller needs to restart the pipe's queue
    /// empty, then `CLEAR_FEATURE(ENDPOINT_HALT)` to the device, sequenced and
    /// bounded by `msc_logic::clear_halt_by` (every step starts only while
    /// `deadline` hasn't passed). True when the queue restarted and the device
    /// cleared its halt. On xHCI the steps are the previous ones, unchanged:
    /// Reset or Stop Endpoint, Set TR Dequeue, then the CLEAR_FEATURE.
    #[cfg(feature = "usb-storage")]
    pub fn recover(
        &mut self,
        pipe: &mut Pipe,
        deadline: Option<super::msc_logic::Deadline>,
        now: fn() -> u64,
    ) -> bool {
        struct Steps<'a> {
            claimed: &'a mut Claimed,
            pipe: &'a mut Pipe,
            now: fn() -> u64,
        }
        impl super::msc_logic::HaltClear for Steps<'_> {
            fn now(&mut self) -> u64 {
                (self.now)()
            }
            fn stop_endpoint(&mut self, until: Option<u64>) -> bool {
                match (&*self.claimed, &*self.pipe) {
                    (Claimed::Xhci(c), Pipe::Xhci(p)) => {
                        matches!(c.recover_endpoint_stop(p, true, until), Ok((_, true)))
                    }
                    // An EHCI queue head stops itself when it halts.
                    #[cfg(feature = "usb-ehci")]
                    (Claimed::Ehci(_), Pipe::Ehci(_)) => true,
                    #[cfg(feature = "usb-ehci")]
                    _ => false,
                }
            }
            fn set_dequeue(&mut self, until: Option<u64>) -> bool {
                match (&*self.claimed, &mut *self.pipe) {
                    (Claimed::Xhci(c), Pipe::Xhci(p)) => c.recover_endpoint_requeue(p, until),
                    // EHCI: restart the queue head on an empty qTD ring.
                    #[cfg(feature = "usb-ehci")]
                    (Claimed::Ehci(_), Pipe::Ehci(p)) => {
                        p.requeue();
                        true
                    }
                    #[cfg(feature = "usb-ehci")]
                    _ => false,
                }
            }
            fn clear_feature(&mut self, until: Option<u64>) -> bool {
                match (&mut *self.claimed, &*self.pipe) {
                    (Claimed::Xhci(c), Pipe::Xhci(p)) => {
                        c.clear_endpoint_halt_until(p.dci, until).is_ok()
                    }
                    // EHCI control transfers carry their own bound.
                    #[cfg(feature = "usb-ehci")]
                    (Claimed::Ehci(c), Pipe::Ehci(p)) => c.clear_endpoint_halt(p).is_ok(),
                    #[cfg(feature = "usb-ehci")]
                    _ => false,
                }
            }
        }
        super::msc_logic::clear_halt_by(
            &mut Steps {
                claimed: self,
                pipe,
                now,
            },
            deadline,
        )
    }

    /// The device's place on the bus (review 485), what a host needs to build
    /// its endpoints: see [`Link`].
    pub fn link(&self, speed: super::UsbSpeed) -> Link {
        match self {
            Claimed::Xhci(c) => {
                let (address, tt) = c.link();
                Link {
                    address,
                    speed,
                    tt: tt.map(|(hub, port)| TtPort { hub, port }),
                }
            }
            // E1 drives high-speed devices only: no TT.
            #[cfg(feature = "usb-ehci")]
            Claimed::Ehci(d) => Link {
                address: d.address,
                speed,
                tt: None,
            },
        }
    }
}

impl Pipe {
    /// Queue one transfer of `len` bytes at `addr` and start it. Returns the
    /// slot its [`Completion`] will carry (always below [`SLOT_TABLE`]).
    pub fn submit(&mut self, addr: FencedDmaAddr, len: u32) -> usize {
        match self {
            Pipe::Xhci(p) => p.submit(addr, len),
            #[cfg(feature = "usb-ehci")]
            Pipe::Ehci(p) => p.submit(addr, len),
        }
    }

    /// Drain this pipe's finished transfers (process context).
    pub fn completions(&mut self) -> Completions {
        match self {
            Pipe::Xhci(p) => Completions::Xhci(p.completions_indexed()),
            #[cfg(feature = "usb-ehci")]
            Pipe::Ehci(p) => Completions::Ehci(p.completions().into_iter()),
        }
    }

    /// The xHCI Device Context Index behind this pipe, if it is an xHCI pipe
    /// (the xHCI flood gate's route).
    #[cfg(feature = "neo-test")]
    pub fn xhci_dci(&self) -> Option<u8> {
        match self {
            Pipe::Xhci(p) => Some(p.dci),
            #[cfg(feature = "usb-ehci")]
            Pipe::Ehci(_) => None,
        }
    }
}
