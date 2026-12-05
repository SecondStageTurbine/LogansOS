// SPDX-License-Identifier: MPL-2.0
//! Transport ring KATs: the 2^32 rule, the TFD, ring indexes and doorbells,
//! and the context-info v2 / peripheral-scratch bytes, all laid out by hand.

use crate::ring_logic::*;

const G4: u64 = 1 << 32;

#[test]
fn four_gib_rule_uses_the_end_address() {
    // ends one byte short of the line: fine
    assert_eq!(check_dma(G4 - 0x1000, 0xFFF), Ok(()));
    // ends exactly ON the line: the device's rule counts it (addr + len)
    assert_eq!(
        check_dma(G4 - 0x1000, 0x1000),
        Err(RingError::Crosses4G {
            addr: G4 - 0x1000,
            len: 0x1000
        })
    );
    // straddles
    assert!(check_dma(G4 - 8, 16).is_err());
    // wholly above 4 GiB is allowed: there is no below-4-GiB requirement
    assert_eq!(check_dma(G4, 0x1000), Ok(()));
    assert_eq!(check_dma(5 * G4 + 0x10, 0x100), Ok(()));
    assert!(check_dma(2 * G4 - 0x1000, 0x1000).is_err());
    // totality
    assert_eq!(check_dma(0x1000, 0), Err(RingError::ZeroLength));
    assert_eq!(check_dma(u64::MAX - 1, 2), Err(RingError::Overflow));
    assert_eq!(check_dma(u64::MAX - 1, 1), Ok(()));
}

#[test]
fn tfd_bytes() {
    let mut t = [0xEEu8; TFD_LEN];
    encode_tfd(&[(0x1_2345_6000, 20), (0xFFFF_F000, 0xFFF)], &mut t).unwrap();
    #[rustfmt::skip]
    let head = [
        0x02, 0x00,                                              // num_tbs
        0x14, 0x00,  0x00, 0x60, 0x45, 0x23, 0x01, 0x00, 0x00, 0x00, // tb0 len 20, addr
        0xff, 0x0f,  0x00, 0xf0, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, // tb1 len 0xfff
    ];
    assert_eq!(&t[..22], &head);
    assert!(t[22..].iter().all(|&b| b == 0));
    // a TB ending on the 4 GiB line is refused, not split
    assert_eq!(
        encode_tfd(&[(0xFFFF_F000, 0x1000)], &mut t),
        Err(RingError::Crosses4G {
            addr: 0xFFFF_F000,
            len: 0x1000
        })
    );
    assert_eq!(
        encode_tfd(&[(0x1000, 1); 26], &mut t),
        Err(RingError::TooManyTbs)
    );
    assert_eq!(
        encode_tfd(&[(0x1000, 0x1_0000)], &mut t),
        Err(RingError::TbTooLong { len: 0x1_0000 })
    );
}

#[test]
fn tx_ring_indexes() {
    assert!(TxRing::new(0, 100).is_err());
    assert!(TxRing::new(0, 64).is_err()); // below SC's min_txq_size
    let mut q = TxRing::new(3, 128).unwrap();
    assert_eq!((q.used(), q.free()), (0, 127));
    for i in 0..127u32 {
        assert_eq!(q.push().unwrap(), (i, i));
    }
    assert_eq!(q.push(), Err(RingError::RingFull));
    assert_eq!(q.doorbell(), 0x0003_007F); // write ptr 127 | queue 3 << 16
    assert_eq!(q.seq(0x7F), 0x037F);
    assert_eq!(seq_parts(0x037F), (3, 0x7F));
    // the device reports it consumed up to 100
    assert_eq!(q.reclaim_to(100), Ok(100));
    assert_eq!(q.used(), 27);
    // a reclaim beyond the write pointer is refused
    assert_eq!(q.reclaim_to(200), Err(RingError::BadIndex { idx: 200 }));
}

#[test]
fn tx_ring_wraps_the_pointer_space() {
    // the pointer runs modulo 65536 while the slot runs modulo the window
    let mut q = TxRing::new(0, 128).unwrap();
    for n in 0..65_600u32 {
        let (slot, ptr) = q.push().unwrap();
        assert_eq!(slot, n % 128);
        assert_eq!(ptr, n % 65_536);
        q.reclaim_to((n + 1) % 65_536).unwrap();
    }
    assert_eq!(q.doorbell(), 65_600 - 65_536);
}

#[test]
fn ring_size_fields() {
    assert_eq!(tfd_cb_size(128), Ok(4));
    assert_eq!(tfd_cb_size(256), Ok(5));
    assert!(tfd_cb_size(4).is_err());
    assert!(tfd_cb_size(129).is_err());
    assert_eq!(RxRing::new(0, 512).unwrap().cb_size(), 9);
    assert_eq!(RxRing::new(0, 8192).unwrap().cb_size(), 13);
    assert!(RxRing::new(0, 500).is_err());
}

#[test]
fn rx_ring_and_descriptors() {
    let mut r = RxRing::new(0, 512).unwrap();
    for _ in 0..13 {
        r.post();
    }
    // write 13 rounds down to 8; queue 0 selector (0 + 512) << 16
    assert_eq!(r.doorbell(), 0x0200_0008);
    // device closed 3; then wraps: closed index is masked to the ring
    assert_eq!(r.ready(3), 3);
    assert_eq!(r.take(3), Some(0));
    assert_eq!(r.ready(512 + 3), 2);
    #[rustfmt::skip]
    let free = [
        0x34, 0x12,  0x00, 0x00, 0x00, 0x00, 0x00, 0x00,  // rbid 0x1234, reserved
        0x00, 0x30, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00,   // addr 0x2_0000_3000
    ];
    assert_eq!(encode_rx_free(0x1234, 0x2_0000_3000, 4096), Ok(free));
    assert!(encode_rx_free(1, G4 - 4096, 4096).is_err());
    assert_eq!(
        decode_rx_used(&[0x34, 0x12, 0x01, 0x00]),
        RxCompletion {
            rbid: 0x1234,
            fragmented: true
        }
    );
}

#[test]
fn rx_frame_header() {
    assert_eq!(
        rx_frame(&[0x9c, 0x00, 0x05, 0x00, 1, 0, 0, 0x80]),
        Some(RxFrame {
            len_n_flags: 0x0005_009c,
            len: 0x9c,
            queue: 5
        })
    );
    assert_eq!(rx_frame(&[0x00, 0x00, 0x55, 0x55]), None); // FRAME_INVALID
    assert_eq!(rx_frame(&[0x00, 0x40, 0x00, 0x00]), None); // length 0
    assert_eq!(rx_frame(&[0x10, 0x00]), None);
}

fn addrs() -> BootAddrs {
    BootAddrs {
        prph_info: 0x1_0000_0000,
        prph_scratch: 0x1_0000_1000,
        rb_stts: 0x1_0000_5000,
        cmdq_tfds: 0x1_0001_0000,
        cmdq_size: 128,
        rx_free: 0x1_0002_0000,
        rx_used: 0x1_0003_0000,
        num_rbds: 512,
    }
}

#[test]
fn context_info_v2_bytes() {
    let mut c = [0xEEu8; CTXT_INFO_V2_LEN];
    encode_ctxt_info_v2(&addrs(), &mut c).unwrap();
    #[rustfmt::skip]
    let want: [u8; 104] = [
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  // version, size, config
        0x00, 0x00, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  // prph_info_base_addr
        0x00, 0x50, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  // cr_head_idx_arr = rb_stts
        0x00, 0x08, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  // tr_tail = prph_info + 2048
        0x00, 0x0c, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  // cr_tail = prph_info + 3072
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  // tr_head
        0x00, 0x00, 0x00, 0x00,                           // cr/tr idx arr sizes
        0x00, 0x00, 0x01, 0x00,  0x01, 0x00, 0x00, 0x00,  // mtr_base = cmd queue
        0x00, 0x00, 0x03, 0x00,  0x01, 0x00, 0x00, 0x00,  // mcr_base = rx used ring
        0x04, 0x00,  0x09, 0x00,                          // mtr 128 -> 4, mcr 512 -> 9
        0x00, 0x00,  0x00, 0x00,  0x00, 0x00,  0x00, 0x00, // doorbell, msi vectors
        0x00, 0x00, 0x00, 0x00,                           // opt header/footer sizes
        0x00, 0x00,  0x00, 0x00,                          // ring flags, prph msi
        0x00, 0x10, 0x00, 0x00,  0x01, 0x00, 0x00, 0x00,  // prph_scratch_base
        0x7c, 0x06, 0x00, 0x00,                           // prph_scratch_size 1660
        0x00, 0x00, 0x00, 0x00,                           // reserved
    ];
    assert_eq!(c, want);
    // a ring crossing a 4 GiB line is refused
    let mut a = addrs();
    a.rx_used = 2 * G4 - 0x400;
    assert!(encode_ctxt_info_v2(&a, &mut c).is_err());
    let mut a = addrs();
    a.num_rbds = 500;
    assert_eq!(
        encode_ctxt_info_v2(&a, &mut c),
        Err(RingError::BadRingSize { size: 500 })
    );
}

#[test]
fn prph_scratch_bytes() {
    assert_eq!(PRPH_SCRATCH_LEN, 1660); // ctrl 84 + 4 + 4 + 32 + 3 * 512
    assert_eq!(PRPH_SCRATCH_FULL_LEN, 1724);
    let mut s = [0xEEu8; PRPH_SCRATCH_LEN];
    encode_prph_scratch(
        0x0000_0480,
        RbSize::K4,
        0x1_0002_0000,
        512,
        &DramMap {
            lmac: &[(0x1_0040_0000, 0x8000)],
            umac: &[(0x1_0050_0000, 0x8000), (0x1_0050_8000, 0x10)],
            paging: &[(0x1_0060_0000, 0x678)],
        },
        &mut s,
    )
    .unwrap();
    #[rustfmt::skip]
    let head: [u8; 60] = [
        0x80, 0x04, 0x00, 0x00,  0xaf, 0x01, 0x00, 0x00,  // mac_id, version, size 431 dw
        0x00, 0x00, 0x0f, 0x00,  0x00, 0x00, 0x00, 0x00,  // control: 4K | MTR_MODE | 256B
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  // pnvm_cfg (set after ALIVE)
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  // hwm_cfg
        0x00, 0x00, 0x02, 0x00,  0x01, 0x00, 0x00, 0x00,  // free_rbd_addr
        0x00, 0x00, 0x00, 0x00,                           // rbd reserved
    ];
    assert_eq!(&s[..60], &head);
    assert!(s[60..124].iter().all(|&b| b == 0));
    // DRAM map: umac[] at 124, lmac[] at 636, paging[] at 1148
    assert_eq!(
        &s[124..140],
        &[0, 0, 0x50, 0, 1, 0, 0, 0, 0, 0x80, 0x50, 0, 1, 0, 0, 0]
    );
    assert_eq!(&s[636..644], &[0, 0, 0x40, 0, 1, 0, 0, 0]);
    assert_eq!(&s[1148..1156], &[0, 0, 0x60, 0, 1, 0, 0, 0]);
    // after ALIVE: the PNVM base and size
    set_pnvm(&mut s, 0x1_0070_0000, 33_772).unwrap();
    assert_eq!(&s[16..28], &[0, 0, 0x70, 0, 1, 0, 0, 0, 0xec, 0x83, 0, 0]);
    // a section crossing the line is refused
    assert!(
        encode_prph_scratch(
            0x480,
            RbSize::K4,
            0x1000,
            8,
            &DramMap {
                lmac: &[(G4 - 0x10, 0x20)],
                umac: &[],
                paging: &[],
            },
            &mut s
        )
        .is_err()
    );
}

#[test]
fn kick_plan_order() {
    assert_eq!(
        kick_plan(0x1_0000_2000, 0x1_0000_3000, 13_944).unwrap(),
        [
            RegWrite::W64(0x118, 0x1_0000_2000),
            RegWrite::W64(0x120, 0x1_0000_3000),
            RegWrite::W32(0x128, 13_944),
            RegWrite::SetBits32(0x000, 1 << 1),
        ]
    );
}
