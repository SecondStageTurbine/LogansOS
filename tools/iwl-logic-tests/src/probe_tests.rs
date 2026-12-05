// SPDX-License-Identifier: MPL-2.0
//! Identity-probe KATs: register field decoding, every verdict branch, and
//! the exact screen lines.

use crate::probe_logic::*;

/// SC A-step (type 0x048, step 0) and WH B-step (type 0x113, step 1).
const REV_SC_A: u32 = 0x0000_0480;
const RF_WH_B: u32 = 0x0011_3100;

fn csrs(hw_rev: u32, rf_id: u32) -> Csrs {
    Csrs {
        hw_if_config: 0x0080_0000,
        gp_cntrl: 0x0800_0000,
        hw_rev,
        rf_id,
    }
}

#[test]
fn field_decoding() {
    assert_eq!(mac_type(REV_SC_A), 0x048);
    assert_eq!(mac_step(REV_SC_A), 0);
    assert_eq!(rf_type(RF_WH_B), 0x113);
    assert_eq!(rf_step(RF_WH_B), 1);
    assert!(!rf_cdb(RF_WH_B));
    assert!(rf_cdb(RF_WH_B | 0x1000_0000));
    assert!(rf_jacket(0x2000_0000));
    assert_eq!(step_letter(0), b'a');
    assert_eq!(step_letter(2), b'c');
    assert_eq!(step_letter(0xE), b'a');
    assert_eq!(step_letter(0xF), b'z');
    // subsystem 0x0114: RF id nibble 1, not bandwidth-limited
    assert_eq!(subsys_rf_id(0x0114), 1);
    assert!(!subsys_bw_limited(0x0114));
    assert!(subsys_bw_limited(0x0314));
}

#[test]
fn verdict_branches() {
    assert_eq!(verdict(&csrs(REV_SC_A, RF_WH_B)), Verdict::Pinned);
    assert_eq!(
        verdict(&csrs(0xFFFF_FFFF, 0xFFFF_FFFF)),
        Verdict::NoResponse
    );
    assert_eq!(verdict(&csrs(0, 0)), Verdict::HwRevZero);
    assert_eq!(
        verdict(&csrs(0x0000_0470, RF_WH_B)),
        Verdict::UnexpectedMac { mac: 0x047 }
    );
    assert_eq!(verdict(&csrs(REV_SC_A, 0)), Verdict::RfBlank);
    assert_eq!(
        verdict(&csrs(REV_SC_A, 0x0011_2100)),
        Verdict::UnexpectedRf { rf: 0x112 }
    );
    // WH C-step: SC/WH, but no pinned image for it
    assert_eq!(
        verdict(&csrs(REV_SC_A, 0x0011_3200)),
        Verdict::NotPinnedStep
    );
    // SC B-step
    assert_eq!(verdict(&csrs(0x0000_0481, RF_WH_B)), Verdict::NotPinnedStep);
    // CDB
    assert_eq!(
        verdict(&csrs(REV_SC_A, RF_WH_B | 0x1000_0000)),
        Verdict::NotPinnedStep
    );
}

#[test]
fn firmware_prefix() {
    let mut b = [0u8; 32];
    let n = fw_prefix(&csrs(REV_SC_A, RF_WH_B), &mut b).unwrap();
    assert_eq!(&b[..n], PINNED_PREFIX.as_bytes());
    assert_eq!(&b[..n], b"iwlwifi-sc-a0-wh-b0");
    let n = fw_prefix(&csrs(REV_SC_A, 0x0011_3200 | 0x1000_0000), &mut b).unwrap();
    assert_eq!(&b[..n], b"iwlwifi-sc-a0-wh4-c0");
    let n = fw_prefix(&csrs(0x0000_0490, 0x0011_2200), &mut b).unwrap();
    assert_eq!(&b[..n], b"iwlwifi-sc2-a0-fm-c0");
    assert_eq!(fw_prefix(&csrs(0x0000_0470, RF_WH_B), &mut b), None);
}

#[test]
fn bar0_decoding() {
    assert_eq!(bar0_base(0x8410_0004, 0x0000_0040), Ok(0x40_8410_0000));
    assert_eq!(bar0_base(0x8410_0000, 0xdead), Ok(0x8410_0000));
    assert_eq!(bar0_base(0x0000_0004, 0), Err(Verdict::Bar0Unassigned));
    assert_eq!(bar0_base(0x0000_e001, 0), Err(Verdict::Bar0NotMem));
    assert_eq!(bar0_base(0x8410_0006, 0), Err(Verdict::Bar0NotMem));
}

fn raw() -> Raw {
    Raw {
        bdf: (0, 0x14, 3),
        vendor: 0x8086,
        device: 0xE340,
        subsys_vendor: 0x8086,
        subsys: 0x0114,
        revision: 0,
        class: 0x02_80_00,
        command: 0x0406,
        bar0_lo: 0x8410_0004,
        bar0_hi: 0x0000_0040,
        pmcsr: Some(0x0008),
        csrs: Some(csrs(REV_SC_A, RF_WH_B)),
    }
}

#[test]
fn screen_lines_exact() {
    let l = lines(&raw(), false);
    assert_eq!(
        l[0].as_str(),
        "iwl: 00:14.3 8086:e340 sub 8086:0114 rev 00 cls 028000"
    );
    assert_eq!(
        l[1].as_str(),
        "iwl: cmd 0406 bar0 00000040:84100004 mem-set-by-probe no"
    );
    assert_eq!(
        l[2].as_str(),
        "iwl: if 00800000 gp 08000000 rev 00000480 rf 00113100"
    );
    assert_eq!(
        l[3].as_str(),
        "iwl: mac 048/a rf 113/b cdb 0 fw iwlwifi-sc-a0-wh-b0 PINNED-IMAGE-MATCHES"
    );
    // if 0x00800000: neither ME bit; gp 0x08000000: switch on, clock not ready
    assert_eq!(
        l[4].as_str(),
        "iwl: pm D0 me-own 0 amt-up 0 rf-switch-on 1 mac-clk 0 init-done 0"
    );
    for x in &l {
        assert!(x.as_str().len() <= 80, "{} too wide", x.as_str());
    }
}

#[test]
fn screen_lines_without_csrs() {
    let mut r = raw();
    r.bar0_lo = 0x0000_0004;
    r.bar0_hi = 0;
    r.csrs = None;
    let l = lines(&r, true);
    assert_eq!(
        l[1].as_str(),
        "iwl: cmd 0406 bar0 00000000:00000004 mem-set-by-probe yes"
    );
    assert_eq!(l[2].as_str(), "iwl: csr not read");
    assert_eq!(l[3].as_str(), "iwl: verdict BAR0-UNASSIGNED");
    r.pmcsr = Some(0x0003);
    assert_eq!(lines(&r, false)[4].as_str(), "iwl: pm D3hot");
    r.pmcsr = None;
    assert_eq!(lines(&r, false)[4].as_str(), "iwl: pm none");
}

#[test]
fn screen_line_for_blank_rf() {
    let mut r = raw();
    r.csrs = Some(csrs(REV_SC_A, 0));
    let l = lines(&r, false);
    assert_eq!(
        l[3].as_str(),
        "iwl: mac 048/a rf 000/a cdb 0 fw - RF-BLANK-OTP"
    );
}

#[test]
fn platform_presence_scan() {
    // a DSDT fragment naming WRDS and WGDS as methods (0x14 MethodOp), and an
    // SSDT holding the Wi-Fi _DSM UUID buffer and GLAI
    #[rustfmt::skip]
    let dsdt: &[u8] = &[
        b'D', b'S', b'D', b'T', 0, 0, 0, 0,
        0x14, 0x08, b'W', b'R', b'D', b'S', 0x00, 0xa4, 0x00,
        0x14, 0x08, b'W', b'G', b'D', b'S', 0x00, 0xa4, 0x00,
    ];
    #[rustfmt::skip]
    let ssdt: &[u8] = &[
        b'S', b'S', b'D', b'T', 0x11, 0x13, 0x0a, 0x10,
        0xbf, 0x02, 0x12, 0xf2, 0x78, 0x8f, 0xc6, 0x4d,
        0xa5, 0xb3, 0x1f, 0x73, 0x8e, 0x28, 0x5a, 0xde,
        0x08, b'G', b'L', b'A', b'I', 0x01,
    ];
    let p = platform_presence([dsdt, ssdt]);
    // WRDS bit 0, WGDS bit 2, GLAI bit 13
    assert_eq!(p.names, 0b0010_0000_0000_0101);
    assert!(p.dsm_uuid);
    assert_eq!((p.blocks, p.bytes), (2, dsdt.len() + ssdt.len()));
    let l = platform_lines(&p);
    assert_eq!(
        l[0].as_str(),
        "iwl: acpi blocks 2 bytes 56 dsm-uuid yes names 2005"
    );
    assert_eq!(l[1].as_str(), "iwl: has WRDS WGDS GLAI");
    // QEMU-like tables: nothing
    let q = platform_presence([&b"DSDT____nothing here"[..]]);
    assert_eq!((q.names, q.dsm_uuid), (0, false));
    assert_eq!(platform_lines(&q)[1].as_str(), "iwl: has none");
    // the worst case still fits one line
    let all = Presence {
        names: 0x3fff,
        dsm_uuid: true,
        blocks: 12,
        bytes: 1_234_567,
    };
    assert!(platform_lines(&all)[1].as_str().len() <= 80);
}

#[test]
fn command_write_never_replays_status() {
    // The dword written at config offset 0x04: COMMAND in bits 15:0,
    // STATUS in bits 31:16. STATUS bits 8, 11-15 are write-one-to-clear,
    // so the upper half must be zero whatever COMMAND is.
    assert_eq!(command_dword(0x0406), 0x0000_0406);
    assert_eq!(command_dword(0x0402), 0x0000_0402);
    assert_eq!(command_dword(0xffff), 0x0000_ffff);
    for c in [0u16, 1, 2, 4, 0x400, 0x0507, 0xffff] {
        assert_eq!(
            command_dword(c) >> 16,
            0,
            "STATUS half for COMMAND {c:#06x}"
        );
        assert_eq!(command_dword(c) as u16, c);
    }
}

#[test]
fn acpi_unreadable_has_its_own_line() {
    // never the same text as either presence line, and fits the screen
    assert!(ACPI_UNREADABLE_LINE.starts_with("iwl: acpi UNREADABLE"));
    assert!(ACPI_UNREADABLE_LINE.len() <= 80);
    let none = platform_lines(&Presence::default());
    assert_ne!(ACPI_UNREADABLE_LINE, none[0].as_str());
    assert_ne!(ACPI_UNREADABLE_LINE, none[1].as_str());
}
