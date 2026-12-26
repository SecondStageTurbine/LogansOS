// SPDX-License-Identifier: MPL-2.0
//! OT-134 P0b probe: spins in ring 3 and never makes a syscall, so it ends
//! only from an interrupt's tail: a refused return address (`irq_tail_refuse`)
//! or an exit the tail takes for a dying or force-killed process
//! (`irq_tail_exits`).

#![no_std]
#![no_main]

use fault_probe::panic_exit;

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    panic_exit()
}
