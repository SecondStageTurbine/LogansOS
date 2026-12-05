// SPDX-License-Identifier: MPL-2.0
//! KATs for the app hues (OT-127 I4).

use crate::app_hues::{APPS, hue};

/// An accent is non-text UI: 3:1 against the chip's own floor (WCAG 1.4.11).
#[test]
fn every_accent_shows_on_the_chip() {
    const CHIP: u32 = 0x0022_2A3C;
    for app in APPS {
        let r = crate::contrast::ratio(hue(app), CHIP);
        assert!(r >= 3.0, "{app:?}: {r:.2}");
    }
}
