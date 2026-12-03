// SPDX-License-Identifier: MPL-2.0
//! OT-61 S0: the closure probe for Servo 0.8.0's layout + script on
//! x86_64-unknown-neoplutarch (docs/THINK-2026-12-02-ot61-script-in-the-page.md
//! §3). Its gate is the build: every crate of the closure compiles and the
//! binary links. Nothing here runs script; S1 does that.
#![no_main]
#![feature(random)]

const TAG: &str = "[ script-closure-probe ]";

/// getrandom 0.4's custom backend (`.cargo/config.toml` sets
/// `getrandom_backend="custom"`), the same as layout-smoke's: the kernel
/// CSPRNG through std's own entropy source, so it adds no syscall site.
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> Result<(), getrandom04::Error> {
    use std::random::{DefaultRandomSource, RandomSource};
    if len != 0 {
        DefaultRandomSource.fill_bytes(unsafe { std::slice::from_raw_parts_mut(dest, len) });
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    // The C/C++ runtime SpiderMonkey, HarfBuzz and zlib run on.
    neo_crt::init();
    println!("{TAG} start: servo-layout 0.8.0 and servo-script 0.8.0 linked");
    // Both crates' entry points are linked in (taken, not called: S0 is a
    // build gate).
    let init = std::hint::black_box(script::init as fn() -> script::JSEngineSetup);
    let _factory = std::hint::black_box(layout::LayoutFactoryImpl());
    println!("{TAG} ok(1) script::init is at {:p}", init as *const ());
    std::process::exit(0)
}
