// SPDX-License-Identifier: MPL-2.0
//! The opt-in check against the real pinned firmware file.
//!
//! The file is not in this repository (shipping Intel's firmware needs
//! J.c.'s decision), and the gate is hermetic (no network), so this runs
//! only when `IWL_UCODE_PATH` names a local copy. To run it:
//!
//! ```sh
//! git clone --filter=blob:none --no-checkout \
//!     https://gitlab.com/kernel-firmware/linux-firmware.git /tmp/lfw
//! git -C /tmp/lfw show f567178d07c4873df35be4c7ae6bf2f3d289e860:intel/iwlwifi/iwlwifi-sc-a0-wh-b0-c109.ucode \
//!     > /tmp/iwl.ucode
//! IWL_UCODE_PATH=/tmp/iwl.ucode cargo test -p iwl-logic-tests real_image -- --nocapture
//! ```
//!
//! The expected numbers are container metadata of that exact file (TLV
//! offsets and lengths, section counts), cross-checked against the
//! relay-492 fact-check's independent read (IML header at 658164, payload
//! 13944; PNVM header at 1971440, payload 169336). No firmware content is
//! interpreted.

use crate::dma_ledger_logic::PAGE;
use crate::ledger_tests::PINNED_FW;
use crate::ucode_logic::*;
use sha2::{Digest, Sha256};

fn load() -> Option<Vec<u8>> {
    let path = std::env::var_os("IWL_UCODE_PATH")?;
    Some(std::fs::read(path).expect("IWL_UCODE_PATH is set but unreadable"))
}

#[test]
fn pinned_file_matches_the_parser_and_the_ledger() {
    let Some(b) = load() else {
        eprintln!("real_image: IWL_UCODE_PATH not set; skipped (opt-in, see module docs)");
        return;
    };
    assert_eq!(b.len(), PIN_LEN);
    let hex: String = Sha256::digest(&b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    assert_eq!(hex, PIN_SHA256);

    let i = validate(&b).unwrap();
    assert_eq!(
        i.version,
        FwVersion {
            major: 109,
            minor: 0xb165_461c,
            local: 0
        }
    );
    assert_eq!((i.lmac.count, i.umac.count, i.paging.count), (29, 19, 24));
    assert_eq!(
        i.iml,
        Span {
            off: 658_164 + 8,
            len: 13_944
        }
    );
    assert_eq!(
        i.pnvm,
        Some(Span {
            off: 1_971_440 + 8,
            len: 169_336
        })
    );
    assert_eq!(i.phy_sku, Some(0x0033_0018));
    assert_eq!(i.num_cpus, Some(2));
    assert!(i.lmac.largest <= MAX_SECTION_BYTES);

    // the command versions the host implements are the ones declared
    let t = i.cmd_versions.unwrap();
    let v = |g, c| cmd_version(&b, t, g, c).unwrap();
    assert_eq!(v(0x00, 0x01).notif_ver, 8); // ALIVE
    assert_eq!(v(0x01, 0x6a).cmd_ver, 3); // PHY_CONFIGURATION
    assert_eq!(v(0x01, 0x0c).cmd_ver, 5); // SCAN_CFG
    assert_eq!(v(0x01, 0x0d).cmd_ver, 18); // SCAN_REQ_UMAC
    assert_eq!(v(0x00, 0xb5).notif_ver, 3); // SCAN_ITERATION_COMPLETE
    assert_eq!(v(0x00, 0x0f).notif_ver, 1); // SCAN_COMPLETE
    assert_eq!(v(0x0c, 0xfe).notif_ver, 1); // PNVM_INIT_COMPLETE

    // the ledger's footprint, re-derived from the file
    let mut pages = [0u64; 3];
    for_each_section(&b, |img, _, _, sp| {
        let k = match img {
            Image::Lmac => 0,
            Image::Umac => 1,
            Image::Paging => 2,
        };
        pages[k] += (sp.len as u64).div_ceil(PAGE);
    })
    .unwrap();
    assert_eq!(
        pages,
        [
            PINNED_FW.lmac_pages,
            PINNED_FW.umac_pages,
            PINNED_FW.paging_pages
        ]
    );

    // eight PNVM SKU blocks, every one for SC (0x048) + WH (0x113), two chunks each
    // the whole embedded stream passes the strict check (validate ran it too)
    assert_eq!(pnvm_check(&b, i.pnvm.unwrap()), Ok(8));
    let mut blocks = Vec::new();
    pnvm_blocks(&b, i.pnvm.unwrap(), |x| blocks.push(x)).unwrap();
    assert_eq!(blocks.len(), 8);
    assert!(
        blocks
            .iter()
            .all(|x| x.hw == Some((0x048, 0x113)) && x.n_chunks == 2)
    );
    let max = blocks.iter().map(|x| x.chunk_bytes as u64).max().unwrap();
    assert_eq!(max, PINNED_FW.pnvm_bytes);
    // and each SKU selects its own block
    for x in &blocks {
        let s = pnvm_select(&b, i.pnvm.unwrap(), x.sku, 0x048, 0x113).unwrap();
        assert_eq!(
            (s.sku_at, s.n_chunks, s.total_bytes()),
            (x.sku_at, 2, x.chunk_bytes)
        );
    }
}
