// SPDX-License-Identifier: MPL-2.0
//! A frame-level model of the kernel's secret-page order (§3.2, §3.2b),
//! driving the kernel's own [`Slots`] exactly where the kernel moves it, so a
//! cutoff can be taken at every boundary and checked against the frames.
//!
//! The worker's tail is three separate steps (relay 987): the locked slot
//! return, the allocator's free, the charge release. [`Order::DecrementAfterFree`]
//! is the control: it returns the slot after the free, as revision 5 did.

use crate::kernel::{SecretError, Slots, Snapshot};

/// Where one secret frame is, physically.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Frame {
    /// Mapped at its leaf.
    Mapped,
    /// Its leaf is being removed: counted `retiring` from before the clear.
    Retiring { cleared: bool, shot_down: bool },
    /// In the ring.
    Queued,
    /// Popped by the worker, not yet zeroed.
    Worker,
    /// Zeroed, slot still held (the worker, or a test quarantine).
    Zeroed,
    /// Zeroed, slot returned, still the worker's local token: no class.
    ZeroedNoSlot,
    /// Back in the allocator; `charged` until the charge release.
    Allocator { charged: bool },
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Order {
    /// The design: slot return, then free, then uncharge.
    DecrementBeforeFree,
    /// The control: free, then slot return.
    DecrementAfterFree,
}

pub struct Model {
    pub slots: Slots,
    pub frames: Vec<Frame>,
    pub zeroed_bytes: Vec<bool>,
    pub order: Order,
    /// The frame the worker is carrying through its tail, if any.
    carrying: Option<usize>,
}

impl Model {
    pub fn new(order: Order) -> Self {
        Self {
            slots: Slots::new(),
            frames: Vec::new(),
            zeroed_bytes: Vec::new(),
            order,
            carrying: None,
        }
    }

    /// `SYS_MAP_SECRET` for `n` pages: reserve, then publish each.
    pub fn map(&mut self, n: u32) -> Result<Vec<usize>, SecretError> {
        self.slots.reserve(n)?;
        let first = self.frames.len();
        for _ in 0..n {
            self.frames.push(Frame::Mapped);
            self.zeroed_bytes.push(false);
        }
        Ok((first..first + n as usize).collect())
    }

    /// An unmap's preflight passed: raise `retiring`, then clear the leaves.
    pub fn begin_unmap(&mut self, ids: &[usize]) {
        self.slots.begin_retire(ids.len() as u32).unwrap();
        for &i in ids {
            assert_eq!(self.frames[i], Frame::Mapped);
            self.frames[i] = Frame::Retiring {
                cleared: true,
                shot_down: false,
            };
        }
    }

    pub fn shootdown(&mut self, ids: &[usize]) {
        for &i in ids {
            match self.frames[i] {
                Frame::Retiring { cleared: true, .. } => {
                    self.frames[i] = Frame::Retiring {
                        cleared: true,
                        shot_down: true,
                    }
                }
                f => panic!("shootdown of {f:?}"),
            }
        }
    }

    /// The push, after the shootdown completed.
    pub fn push(&mut self, i: usize) {
        assert_eq!(
            self.frames[i],
            Frame::Retiring {
                cleared: true,
                shot_down: true
            },
            "a frame is queued only after its shootdown"
        );
        self.slots.push().unwrap();
        self.frames[i] = Frame::Queued;
    }

    /// The worker pops the oldest queued frame.
    pub fn pop(&mut self) -> Option<usize> {
        assert!(self.carrying.is_none(), "one frame at a time");
        let i = self.frames.iter().position(|f| *f == Frame::Queued)?;
        assert!(self.slots.pop());
        self.frames[i] = Frame::Worker;
        self.carrying = Some(i);
        Some(i)
    }

    pub fn zero(&mut self) {
        let i = self.carrying.expect("zero with nothing popped");
        assert_eq!(self.frames[i], Frame::Worker);
        self.zeroed_bytes[i] = true;
        self.slots.zeroed_one().unwrap();
        self.frames[i] = Frame::Zeroed;
    }

    /// The tail's first step in this order.
    pub fn tail_step1(&mut self) {
        let i = self.carrying.unwrap();
        match self.order {
            Order::DecrementBeforeFree => {
                self.slots.release_slot().unwrap();
                self.frames[i] = Frame::ZeroedNoSlot;
            }
            Order::DecrementAfterFree => {
                assert!(self.zeroed_bytes[i], "freed before its zero");
                self.frames[i] = Frame::Allocator { charged: true };
            }
        }
    }

    pub fn tail_step2(&mut self) {
        let i = self.carrying.unwrap();
        match self.order {
            Order::DecrementBeforeFree => {
                assert!(self.zeroed_bytes[i], "freed before its zero");
                self.frames[i] = Frame::Allocator { charged: true };
            }
            Order::DecrementAfterFree => {
                self.slots.release_slot().unwrap();
            }
        }
    }

    pub fn tail_step3(&mut self) {
        let i = self.carrying.take().unwrap();
        self.frames[i] = Frame::Allocator { charged: false };
    }

    /// The slot count each class should show, from the frames.
    fn expected(&self) -> Snapshot {
        let mut s = Snapshot::default();
        for f in &self.frames {
            match f {
                Frame::Mapped => s.mapped += 1,
                Frame::Retiring { .. } => s.retiring += 1,
                Frame::Queued => s.queued += 1,
                Frame::Worker => s.worker += 1,
                Frame::Zeroed => s.zeroed += 1,
                Frame::ZeroedNoSlot | Frame::Allocator { .. } => {}
            }
        }
        s
    }

    /// The cutoff check: the locked snapshot matches the frames, no frame the
    /// allocator owns is counted, and at most one frame is outside every class.
    pub fn check_cutoff(&self) -> Result<Snapshot, String> {
        let snap = self.slots.snapshot();
        let in_allocator_but_counted = self
            .frames
            .iter()
            .enumerate()
            .filter(|(i, f)| matches!(f, Frame::Allocator { .. }) && self.carrying == Some(*i))
            .count() as u32;
        // Slots the frames actually hold.
        let held = self
            .frames
            .iter()
            .filter(|f| {
                matches!(
                    f,
                    Frame::Mapped
                        | Frame::Retiring { .. }
                        | Frame::Queued
                        | Frame::Worker
                        | Frame::Zeroed
                )
            })
            .count() as u32;
        if snap.total() != held {
            return Err(format!(
                "snapshot counts {} slots, the frames hold {held} \
                 ({in_allocator_but_counted} allocator-owned frame(s) in hand): {snap:?}",
                snap.total()
            ));
        }
        let no_class = self
            .frames
            .iter()
            .filter(|f| **f == Frame::ZeroedNoSlot)
            .count();
        if no_class > 1 {
            return Err(format!("{no_class} frames outside every class"));
        }
        for (i, f) in self.frames.iter().enumerate() {
            if *f == Frame::ZeroedNoSlot && (self.carrying != Some(i) || !self.zeroed_bytes[i]) {
                return Err(format!(
                    "frame {i} outside every class is not the worker's zeroed one"
                ));
            }
        }
        let want = self.expected();
        if want != snap {
            return Err(format!("snapshot {snap:?} != frames {want:?}"));
        }
        Ok(snap)
    }

    pub fn charged(&self, i: usize) -> bool {
        !matches!(self.frames[i], Frame::Allocator { charged: false })
    }
}
