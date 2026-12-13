// SPDX-License-Identifier: MPL-2.0
//! A register model of an HD Audio controller for the sequence tests.

use std::collections::HashMap;

use super::hda_logic::{Hw, bit, reg};

/// One codec on the link.
#[derive(Clone)]
pub struct Codec {
    pub vendor: u32,
    pub revision: u32,
    /// Root node's subordinate-node-count response.
    pub root_nodes: u32,
    /// Function-group type by node id.
    pub fg_types: HashMap<u8, u32>,
    /// Answers nothing when set.
    pub mute: bool,
}

impl Codec {
    pub fn qemu_duplex() -> Self {
        let mut fg_types = HashMap::new();
        fg_types.insert(1, 0x01);
        Self {
            vendor: 0x1af4_0022,
            revision: 0x0010_0101,
            root_nodes: 0x0001_0001,
            fg_types,
            mute: false,
        }
    }
}

pub struct Controller {
    pub gcap: u16,
    pub gctl: u32,
    pub statests: u16,
    pub intctl: u32,
    pub corb_base: u64,
    pub corb_wp: u16,
    pub corb_rp: u16,
    pub corb_ctl: u8,
    pub corb_size: u8,
    pub rirb_base: u64,
    pub rirb_wp: u16,
    pub rint_cnt: u16,
    pub rirb_ctl: u8,
    pub rirb_sts: u8,
    pub rirb_size: u8,
    pub rirb_count: u16,
    pub dplbase: u32,
    /// Stream control byte 0, control byte 2, status, CBL, LVI, FMT, BDL base.
    pub sd_ctl0: [u8; 30],
    pub sd_ctl2: [u8; 30],
    pub sd_sts: [u8; 30],
    pub sd_cbl: [u32; 30],
    pub sd_lvi: [u16; 30],
    pub sd_fmt: [u16; 30],
    pub sd_bdl: [u64; 30],
    pub corb: Vec<u32>,
    pub rirb: Vec<[u8; 8]>,
    pub codecs: HashMap<u8, Codec>,
    /// Microseconds waited so far.
    pub elapsed_us: u64,
    /// Every delay, in order.
    pub delays: Vec<u32>,
    /// Every register write, in order: (offset, width, value).
    pub writes: Vec<(usize, u8, u32)>,
    /// Commands the link carried, in order.
    pub commands: Vec<u32>,

    // --- fault knobs ---
    /// CRST never reads back 0 / never reads back 1.
    pub crst_stuck_high: bool,
    pub crst_stuck_low: bool,
    /// CORBRP's reset bit never reads back set.
    pub corbrp_rst_dead: bool,
    /// CORB RUN / RIRB DMA enable never read back set, or never clear.
    pub corb_run_dead: bool,
    pub engines_stuck_on: bool,
    /// A stream's RUN never clears / SRST never sets.
    pub stream_run_stuck: bool,
    pub stream_srst_dead: bool,
    /// Before the next solicited response, write this many unsolicited ones.
    pub unsolicited_first: u32,
    /// Before the next solicited response, write these solicited ones: late
    /// answers to verbs abandoned before a ring restart.
    pub stale_first: Vec<u32>,
    /// Hold back the next verb's answer until the verb after it is posted
    /// (a slow codec): it then arrives just before that verb's own.
    pub defer_next: bool,
    deferred: Option<(u8, u32)>,
    /// The next solicited response reports this codec address instead.
    pub answer_as: Option<u8>,
    /// Set the overrun bit with the next response.
    pub overrun_next: bool,
    /// RIRB status bits "the interrupt handler" acknowledged.
    pub irq_seen: u8,
    /// Codecs that appear in STATESTS after reset.
    pub present_after_reset: u16,
}

impl Controller {
    /// The emulated controller of the gate: GCAP 0x4401 (64-bit, 4 input and
    /// 4 output streams), 256-entry rings only, one codec at address 0.
    pub fn qemu() -> Self {
        let mut codecs = HashMap::new();
        codecs.insert(0, Codec::qemu_duplex());
        Self {
            gcap: 0x4401,
            gctl: 0,
            statests: 0,
            intctl: 0,
            corb_base: 0,
            corb_wp: 0,
            corb_rp: 0,
            corb_ctl: 0,
            corb_size: 0x42,
            rirb_base: 0,
            rirb_wp: 0,
            rint_cnt: 0,
            rirb_ctl: 0,
            rirb_sts: 0,
            rirb_size: 0x42,
            rirb_count: 0,
            dplbase: 0,
            sd_ctl0: [0; 30],
            sd_ctl2: [0; 30],
            sd_sts: [0; 30],
            sd_cbl: [0; 30],
            sd_lvi: [0; 30],
            sd_fmt: [0; 30],
            sd_bdl: [0; 30],
            corb: vec![0; 256],
            rirb: vec![[0; 8]; 256],
            codecs,
            elapsed_us: 0,
            delays: Vec::new(),
            writes: Vec::new(),
            commands: Vec::new(),
            crst_stuck_high: false,
            crst_stuck_low: false,
            corbrp_rst_dead: false,
            corb_run_dead: false,
            engines_stuck_on: false,
            stream_run_stuck: false,
            stream_srst_dead: false,
            unsolicited_first: 0,
            stale_first: Vec::new(),
            defer_next: false,
            deferred: None,
            answer_as: None,
            overrun_next: false,
            irq_seen: 0,
            present_after_reset: 0x0001,
        }
    }

    fn corb_entries(&self) -> u16 {
        match self.corb_size & 3 {
            0 => 2,
            1 => 16,
            _ => 256,
        }
    }
    fn rirb_entries(&self) -> u16 {
        match self.rirb_size & 3 {
            0 => 2,
            1 => 16,
            _ => 256,
        }
    }

    fn respond(&mut self, cad: u8, response: u32, unsolicited: bool) {
        if self.rirb_ctl & bit::RIRBCTL_DMAEN == 0 {
            return;
        }
        let wp = (self.rirb_wp + 1) % self.rirb_entries();
        let ex = (cad as u32) | if unsolicited { 1 << 4 } else { 0 };
        let mut bytes = [0u8; 8];
        bytes[..4].copy_from_slice(&response.to_le_bytes());
        bytes[4..].copy_from_slice(&ex.to_le_bytes());
        self.rirb[wp as usize] = bytes;
        self.rirb_wp = wp;
        self.rirb_count += 1;
        if self.rirb_count == self.rint_cnt && self.rirb_ctl & bit::RIRBCTL_RINTCTL != 0 {
            self.rirb_sts |= bit::RIRBSTS_RINTFL;
        }
        if self.overrun_next {
            self.overrun_next = false;
            self.rirb_sts |= bit::RIRBSTS_OIS;
        }
    }

    fn execute(&mut self, word: u32) {
        self.commands.push(word);
        let cad = (word >> 28) as u8;
        let nid = ((word >> 20) & 0x7f) as u8;
        let verb = (word >> 8) & 0xfff;
        let payload = (word & 0xff) as u8;
        let Some(codec) = self.codecs.get(&cad).cloned() else {
            return;
        };
        if codec.mute {
            return;
        }
        for _ in 0..self.unsolicited_first {
            self.respond(cad, 0xdead_0000, true);
        }
        self.unsolicited_first = 0;
        for late in core::mem::take(&mut self.stale_first) {
            self.respond(cad, late, false);
        }
        if let Some((from, late)) = self.deferred.take() {
            self.respond(from, late, false);
        }
        let response = if verb == 0xf00 {
            match (nid, payload) {
                (0, 0x00) => codec.vendor,
                (0, 0x02) => codec.revision,
                (0, 0x04) => codec.root_nodes,
                (n, 0x05) => codec.fg_types.get(&n).copied().unwrap_or(0),
                _ => 0,
            }
        } else {
            0
        };
        let from = self.answer_as.take().unwrap_or(cad);
        if self.defer_next {
            self.defer_next = false;
            self.deferred = Some((from, response));
            return;
        }
        self.respond(from, response, false);
    }

    fn corb_run(&mut self) {
        loop {
            if self.corb_ctl & bit::CORBCTL_RUN == 0 {
                return;
            }
            if self.corb_rp & 0xff == self.corb_wp {
                return;
            }
            if self.rirb_count == self.rint_cnt {
                return;
            }
            let rp = ((self.corb_rp & 0xff) + 1) % self.corb_entries();
            self.corb_rp = rp;
            let word = self.corb[rp as usize];
            self.execute(word);
        }
    }

    fn sd(off: usize) -> Option<(usize, usize)> {
        if off < reg::SD_BASE {
            return None;
        }
        let rel = off - reg::SD_BASE;
        let index = rel / reg::SD_STRIDE;
        if index >= 30 {
            return None;
        }
        Some((index, rel % reg::SD_STRIDE))
    }

    fn reset_state(&mut self) {
        self.intctl = 0;
        self.corb_wp = 0;
        self.corb_rp = 0;
        self.corb_ctl = 0;
        self.rirb_wp = 0;
        self.rirb_ctl = 0;
        self.rirb_sts = 0;
        self.rirb_count = 0;
        self.rint_cnt = 0;
        self.sd_ctl0 = [0; 30];
        self.statests = 0;
    }
}

impl Hw for Controller {
    fn r8(&mut self, off: usize) -> u8 {
        match off {
            reg::CORBCTL => self.corb_ctl,
            reg::CORBSTS => 0,
            reg::CORBSIZE => self.corb_size,
            reg::RIRBCTL => self.rirb_ctl,
            reg::RIRBSTS => self.rirb_sts,
            reg::RIRBSIZE => self.rirb_size,
            _ => match Self::sd(off) {
                Some((i, reg::SD_CTL0)) => self.sd_ctl0[i],
                Some((i, reg::SD_CTL2)) => self.sd_ctl2[i],
                Some((i, reg::SD_STS)) => self.sd_sts[i],
                _ => panic!("r8 at {off:#x}"),
            },
        }
    }
    fn r16(&mut self, off: usize) -> u16 {
        match off {
            reg::GCAP => self.gcap,
            reg::STATESTS => self.statests,
            reg::CORBWP => self.corb_wp,
            reg::CORBRP => self.corb_rp,
            reg::RIRBWP => self.rirb_wp,
            reg::RINTCNT => self.rint_cnt,
            _ => panic!("r16 at {off:#x}"),
        }
    }
    fn r32(&mut self, off: usize) -> u32 {
        match off {
            reg::GCTL => self.gctl,
            reg::INTCTL => self.intctl,
            _ => panic!("r32 at {off:#x}"),
        }
    }
    fn w8(&mut self, off: usize, v: u8) {
        self.writes.push((off, 1, v as u32));
        match off {
            reg::CORBCTL => {
                if self.engines_stuck_on && v & bit::CORBCTL_RUN == 0 {
                    return;
                }
                if self.corb_run_dead && v & bit::CORBCTL_RUN != 0 {
                    return;
                }
                self.corb_ctl = v;
                self.corb_run();
            }
            reg::CORBSTS => {}
            reg::CORBSIZE => self.corb_size = (self.corb_size & 0xf0) | (v & 3),
            reg::RIRBCTL => {
                if self.engines_stuck_on && v & bit::RIRBCTL_DMAEN == 0 {
                    return;
                }
                self.rirb_ctl = v;
            }
            reg::RIRBSTS => {
                let had = self.rirb_sts & bit::RIRBSTS_RINTFL != 0;
                self.rirb_sts &= !v;
                if had && self.rirb_sts & bit::RIRBSTS_RINTFL == 0 {
                    self.rirb_count = 0;
                    self.corb_run();
                }
            }
            reg::RIRBSIZE => self.rirb_size = (self.rirb_size & 0xf0) | (v & 3),
            _ => match Self::sd(off) {
                Some((i, reg::SD_CTL0)) => {
                    let mut next = v;
                    if self.stream_run_stuck && self.sd_ctl0[i] & bit::SD_CTL_RUN != 0 {
                        next |= bit::SD_CTL_RUN;
                    }
                    if self.stream_srst_dead {
                        next &= !bit::SD_CTL_SRST;
                    }
                    self.sd_ctl0[i] = next;
                }
                Some((i, reg::SD_CTL2)) => self.sd_ctl2[i] = v,
                Some((i, reg::SD_STS)) => self.sd_sts[i] &= !v,
                _ => panic!("w8 at {off:#x}"),
            },
        }
    }
    fn w16(&mut self, off: usize, v: u16) {
        self.writes.push((off, 2, v as u32));
        match off {
            reg::STATESTS => self.statests &= !v,
            reg::CORBWP => {
                self.corb_wp = v & 0xff;
                self.corb_run();
            }
            reg::CORBRP => {
                if v & bit::CORBRP_RST != 0 {
                    self.corb_rp = if self.corbrp_rst_dead {
                        0
                    } else {
                        bit::CORBRP_RST
                    };
                } else {
                    self.corb_rp = 0;
                }
            }
            reg::RIRBWP => {
                if v & bit::RIRBWP_RST != 0 {
                    self.rirb_wp = 0;
                }
            }
            reg::RINTCNT => self.rint_cnt = v & 0xff,
            _ => match Self::sd(off) {
                Some((i, reg::SD_LVI)) => self.sd_lvi[i] = v,
                Some((i, reg::SD_FMT)) => self.sd_fmt[i] = v,
                _ => panic!("w16 at {off:#x}"),
            },
        }
    }
    fn w32(&mut self, off: usize, v: u32) {
        self.writes.push((off, 4, v));
        match off {
            reg::GCTL => {
                let want = v & bit::GCTL_CRST != 0;
                if want && !self.crst_stuck_low {
                    if self.gctl & bit::GCTL_CRST == 0 {
                        self.statests = self.present_after_reset;
                    }
                    self.gctl |= bit::GCTL_CRST;
                } else if !want && !self.crst_stuck_high {
                    self.gctl &= !bit::GCTL_CRST;
                    self.reset_state();
                }
            }
            reg::INTCTL => self.intctl = v,
            reg::CORBLBASE => self.corb_base = (self.corb_base & !0xffff_ffff) | v as u64,
            reg::CORBUBASE => self.corb_base = (self.corb_base & 0xffff_ffff) | ((v as u64) << 32),
            reg::RIRBLBASE => self.rirb_base = (self.rirb_base & !0xffff_ffff) | v as u64,
            reg::RIRBUBASE => self.rirb_base = (self.rirb_base & 0xffff_ffff) | ((v as u64) << 32),
            reg::DPLBASE => self.dplbase = v,
            reg::DPUBASE => {}
            _ => match Self::sd(off) {
                Some((i, reg::SD_CBL)) => self.sd_cbl[i] = v,
                Some((i, reg::SD_BDPL)) => {
                    self.sd_bdl[i] = (self.sd_bdl[i] & !0xffff_ffff) | v as u64
                }
                Some((i, reg::SD_BDPU)) => {
                    self.sd_bdl[i] = (self.sd_bdl[i] & 0xffff_ffff) | ((v as u64) << 32)
                }
                _ => panic!("w32 at {off:#x}"),
            },
        }
    }
    fn delay_us(&mut self, us: u32) {
        self.elapsed_us += us as u64;
        self.delays.push(us);
    }
    fn corb_put(&mut self, slot: u16, word: u32) {
        self.corb[slot as usize] = word;
    }
    fn rirb_get(&mut self, slot: u16) -> [u8; 8] {
        self.rirb[slot as usize]
    }
    fn take_irq_rirbsts(&mut self) -> u8 {
        core::mem::take(&mut self.irq_seen)
    }
}
