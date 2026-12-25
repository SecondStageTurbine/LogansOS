<!-- SPDX-License-Identifier: CC-BY-4.0 -->
# NOTE: the largest stack frames on `main`, 2026-12-25

Seat Q, for the PM, ahead of any PR. Produced by `cargo xtask stack-depth --frames N` on branch
`claude/stack-depth-largest-frames` (`2c2d50837`, stacked on the 2b.3 checker at `71106d68d`; report only, it
changes no exit code). The kernels are `main`'s code at `12f34fa78`, built with `-Z emit-stack-sizes`.

## How to read it

- **Frame**: the compiler's frame for that one function (`.stack_sizes`), plus what an alignment can add. It
  is one function's share, not a chain's depth.
- **Can be on**, from direct calls only:
  - *inference stack only*: every direct caller chain starts at an entry on the 256 KiB inference stack and
    nothing takes the function's address;
  - *any stack*: it has a direct caller that is not confined to the inference stack, so it can be on a 32 KiB
    thread stack;
  - *reached through a pointer*: no direct caller; a table or a trait object holds its address, so the stack
    is not known from the code (a driver's `bind` is called by the USB port thread this way);
  - *no caller found*: an entry point.
- **The code generation matters more than anything else.** The test kernels the gate runs are unoptimised
  (the dev profile); the shipped image is optimised. The same function's frame is often two to four times
  larger unoptimised: CDC-ECM's bind is 23,048 B unoptimised and 5,832 B in the product build. Seat L's two
  overflows were in test kernels.
- **Three builds**: (A) dev code generation with the product image's feature set: the nearest single build to
  "every driver, unoptimised"; (B) the product image's kernel; (C) dev code generation with default features
  (few drivers; listed only as counts). **None is every test kernel**: a scenario feature can add code that
  is in none of these. A list per scenario kernel is possible (the scenario builds exist in the gate) and is
  not done here.

Counts: (A) 13 of 8,192 B or more, 28 of 4,096 B or more, 77 of 2,048 B or more; (B) 1 of 8,192 B or more, 9 of 4,096 B or more, 20 of 2,048 B or more; (C) 5 of 8,192 B or more, 14 of 4,096 B or more, 41 of 2,048 B or more.

## A. Dev code generation, product feature set: every frame of 4,096 B or more

| Frame, B | Can be on | Function | Direct callers |
|---:|---|---|---|
| 23,048 | **any stack** | `kernel::drivers::usb::cdc_ecm::bind_inner` | `<kernel::drivers::usb::cdc_ecm::CdcEcmDriver as kernel::drivers::usb::UsbClassDriver>::bind` |
| 15,464 | **any stack** | `kernel::drivers::usb::hid_keyboard::bind_inner` | `<kernel::drivers::usb::hid_keyboard::HidKeyboardDriver as kernel::drivers::usb::UsbClassDriver>::bind` |
| 14,968 | **any stack** | `kernel::drivers::usb::hid_mouse::bind_inner` | `<kernel::drivers::usb::hid_mouse::HidMouseDriver as kernel::drivers::usb::UsbClassDriver>::bind` |
| 12,488 | **any stack** | `<spin::once::Once<x86_64::structures::idt::InterruptDescriptorTable>>::try_call_once_slow::<<spin::once::Once<…` | `<spin::once::Once<x86_64::structures::idt::InterruptDescriptorTable>>::try_call_once::<<spin::once::Once<x86_64::structures::idt::InterruptD…` |
| 11,400 | **any stack** | `sha2::sha256::x86::digest_blocks` | `sha2::sha256::x86::compress` |
| 9,960 | **any stack** | `kernel::drivers::i2c_hid::touchpad::bring_up` | `kernel::drivers::i2c_hid::touchpad::init` |
| 9,144 | **any stack** | `sha2::sha256::soft::sha256_digest_block_u32` | `sha2::sha256::soft::compress` |
| 8,488 | **any stack** | `kernel::sched::scheduler::init_cpu_scheduler` | `kernel::sched::scheduler::run_ap_bootstrap; kernel::sched::scheduler::init_bsp` |
| 8,376 | **any stack** | `core::slice::sort::stable::driftsort_main::<kernel::net::dns::NetCandidate, <[kernel::net::dns::NetCandidate]>…` | `<[kernel::net::dns::NetCandidate]>::sort_by_key::<u8, kernel::net::happy_eyeballs::sort_candidates_prefer_ipv6::{closure#0}>` |
| 8,376 | **any stack** | `core::slice::sort::stable::driftsort_main::<&kernel::ai::evict::evict_policy::ResidencyCandidate, <[&kernel::a…` | `<[&kernel::ai::evict::evict_policy::ResidencyCandidate]>::sort_by_key::<(u64, u64), kernel::ai::evict::evict_policy::lru_take::{closure#0}>` |
| 8,376 | inference stack only | `core::slice::sort::stable::driftsort_main::<usize, <[usize]>::sort_by<kernel::ai::generate_logic::apply_top_k:…` | `<[usize]>::sort_by::<kernel::ai::generate_logic::apply_top_k::{closure#0}>` |
| 8,376 | inference stack only | `core::slice::sort::stable::driftsort_main::<usize, <[usize]>::sort_by<kernel::ai::generate_logic::apply_top_p:…` | `<[usize]>::sort_by::<kernel::ai::generate_logic::apply_top_p::{closure#1}>` |
| 8,376 | **any stack** | `core::slice::sort::stable::driftsort_main::<u32, <u32 as core::cmp::PartialOrd>::lt, alloc::vec::Vec<u32>>` | `<alloc::collections::btree::set::BTreeSet<u32> as core::iter::traits::collect::FromIterator<u32>>::from_iter::<core::iter::adapters::map::Ma…` |
| 7,448 | **any stack** | `<kernel::boot_modules::ModuleLease>::plan_with` | `<kernel::boot_modules::ModuleLease>::plan` |
| 6,328 | **any stack** | `<spin::once::Once<[u64; 256]>>::try_call_once_slow::<<spin::once::Once<[u64; 256]>>::call_once<<kernel::mm::pm…` | `<spin::once::Once<[u64; 256]>>::try_call_once::<<spin::once::Once<[u64; 256]>>::call_once<<kernel::mm::pmap::Pmap>::new::{closure#1}>::{clos…` |
| 5,896 | **any stack** | `<kernel::fs::neofs::cache::NeoFsBlockCache>::new` | `<kernel::fs::neofs::inode::NeoFsState>::new` |
| 5,848 | **any stack** | `kernel::drivers::block::write_guard_logic::judge` | `<kernel::drivers::block::GuardedDevice>::judge_guarded` |
| 5,112 | **any stack** | `kernel::fs::neofs::mount::select_superblock` | `<kernel::fs::neofs::mount::NeoFs>::mount; <kernel::fs::neofs::mount::NeoFs>::probe` |
| 5,079 | **any stack** | `kernel::ai::ops::qk_matmul::vnni::matmul_q8_0_q8_0` | `kernel::ai::ops::qk_matmul::matmul_q8_0_q8_0_with_kernel; kernel::ai::ops::qk_matmul::q8_0_vnni_tiled_matches_per_column` |
| 5,032 | **any stack** | `<kernel::acpi::power_logic::Walker>::walk_inner` | `<kernel::acpi::power_logic::Walker>::walk` |
| 4,712 | **any stack** | `<kernel::fs::fat32::Fat32>::mount_readonly` | `kernel::fs::vfs_mount_at_parent` |
| 4,424 | inference stack only | `kernel::ai::gguf_dequant_logic::dequantize_q4_k_tensor` | `kernel::ai::gguf_dequant_logic::dequantize_tensor_data_to_f32` |
| 4,312 | inference stack only | `kernel::ai::qwen_inventory::run_qwen2_attention_ffn_layer` | `kernel::ai::qwen_inventory::token_layers` |
| 4,280 | **any stack** | `<kernel::log::block_sink::BlockDeviceLogSink>::rewrite_header` | `<kernel::log::block_sink::BlockDeviceLogSink>::flush_locked` |
| 4,232 | **any stack** | `kernel::drivers::block::write_guard_logic::start_is_blank` | `kernel::drivers::block::write_guard_logic::judge` |
| 4,216 | **any stack** | `kernel::arch::x86_64::idt::IDT::{closure#0}` | `<kernel::arch::x86_64::idt::IDT::{closure#0} as core::ops::function::FnOnce<()>>::call_once` |
| 4,200 | **any stack** | `<x86_64::structures::idt::InterruptDescriptorTable>::new` | `kernel::arch::x86_64::idt::IDT::{closure#0}` |
| 4,120 | **any stack** | `<spin::once::Once<x86_64::structures::idt::InterruptDescriptorTable>>::call_once::<<spin::lazy::Lazy<x86_64::s…` | `<spin::once::Once<x86_64::structures::idt::InterruptDescriptorTable>>::try_call_once_slow::<<spin::once::Once<x86_64::structures::idt::Inter…` |

## B. Product image kernel: every frame of 2,048 B or more

| Frame, B | Can be on | Function | Direct callers |
|---:|---|---|---|
| 10,552 | **any stack** | `<spin::once::Once<kernel::drivers::block::write_guard_logic::Arming>>::try_call_once_slow::<<spin::once::Once<…` | `<kernel::drivers::block::GuardedDevice>::write_allowed` |
| 7,464 | reached through a pointer | `<kernel::arch::x86_64::idt::IDT::{closure#0} as core::ops::function::FnOnce<()>>::call_once` | none |
| 6,440 | **any stack** | `<kernel::boot_modules::ModuleLease>::reclaim` | `kernel::boot_modules::load_model` |
| 5,832 | reached through a pointer | `<kernel::drivers::usb::cdc_ecm::CdcEcmDriver as kernel::drivers::usb::UsbClassDriver>::bind` | none |
| 4,280 | **any stack** | `<kernel::log::block_sink::BlockDeviceLogSink>::flush_locked` | `__rustc::rust_begin_unwind; <kernel::log::block_sink::BlockDeviceLogSink>::append; kernel::log::flush; and 3 more` |
| 4,136 | **any stack** | `core::slice::sort::stable::driftsort_main::<kernel::net::dns::NetCandidate, <[kernel::net::dns::NetCandidate]>…` | `kernel::arch::x86_64::syscall::sys_net_dial_impl` |
| 4,136 | **any stack** | `core::slice::sort::stable::driftsort_main::<&kernel::ai::evict::evict_policy::ResidencyCandidate, <[&kernel::a…` | `kernel::ai::evict::evict_policy::lru_take` |
| 4,136 | **any stack** | `core::slice::sort::stable::driftsort_main::<u32, <u32 as core::cmp::PartialOrd>::lt, alloc::vec::Vec<u32>>` | `kernel::ai::exec::run` |
| 4,104 | **any stack** | `<spin::once::Once<x86_64::structures::idt::InterruptDescriptorTable>>::try_call_once_slow::<<spin::once::Once<…` | `kernel::arch::x86_64::init_traps_ap; _kernel_start` |
| 3,272 | inference stack only | `kernel::ai::gguf_dequant_logic::dequantize_tensor_data_to_f32` | `<kernel::ai::qwen_inventory::InventoryDecodeState>::step; kernel::ai::qwen_inventory::tensor_to_f32` |
| 3,192 | reached through a pointer | `<kernel::drivers::usb::hid_keyboard::HidKeyboardDriver as kernel::drivers::usb::UsbClassDriver>::bind` | none |
| 3,096 | reached through a pointer | `<kernel::drivers::usb::hid_mouse::HidMouseDriver as kernel::drivers::usb::UsbClassDriver>::bind` | none |
| 2,744 | **any stack** | `kernel::fs::neofs::mount::select_superblock` | `<kernel::fs::neofs::mount::NeoFs>::mount; _kernel_start` |
| 2,664 | **any stack** | `kernel::rng::entropy::collect_entropy_32` | `kernel::arch::x86_64::syscall::sys_getrandom_impl; _kernel_start` |
| 2,472 | inference stack only | `kernel::ai::qwen_inventory::run_qwen2_attention_ffn_layer` | `<kernel::ai::qwen_inventory::InventoryDecodeState>::step` |
| 2,376 | reached through a pointer | `<kernel::fs::neofs::inode::NeoInode as kernel::fs::Inode>::read_at` | none |
| 2,344 | reached through a pointer | `_kernel_start` | none |
| 2,312 | **any stack** | `kernel::sched::scheduler::run_ap_bootstrap` | `kernel::arch::x86_64::smp::ap_entry` |
| 2,263 | **any stack** | `kernel::net::tcp::pump_loopback_egress` | `kernel::arch::x86_64::syscall::sys_net_dial_impl; kernel::arch::x86_64::syscall::sys_socket_send_impl` |
| 2,088 | **any stack** | `kernel::drivers::i2c_hid::touchpad::bring_up` | `_kernel_start` |

## What stands out for a 32 KiB thread stack

1. **The three USB class binds**, unoptimised: CDC-ECM 23,048 B, HID keyboard 15,464 B, **HID mouse 14,968 B**.
   All three are `bind_inner`, called from the driver's `bind`, which the USB port thread reaches through the
   class-driver table. The mouse is the same shape as the two Seat L is fixing and is not on that list as far
   as I know.
2. **`i2c_hid::touchpad::bring_up`, 9,960 B** unoptimised (2,088 B in the product build), called from
   `touchpad::init`.
3. **SHA-256's block functions, 11,400 B and 9,144 B** unoptimised (`sha2::sha256::x86::digest_blocks`,
   `soft::sha256_digest_block_u32`). They are a dependency's code; whoever hashes with SHA-256 on a thread
   stack in a test kernel pays this. They do not appear in the product build's list.
4. **The write guard's arming, 10,552 B in the PRODUCT build**: the `Once` initialiser under
   `GuardedDevice::write_allowed` (it inlines the judge, the table read and GPT validation; unoptimised they
   are separate frames of 5,848 B, 4,232 B and smaller). It is the largest frame in the shipped kernel and it
   runs on whichever thread makes the first guarded write. This is a report of a size, not a change to the
   guard.
5. **The stable sorts, 8,376 B each unoptimised (4,136 B optimised)**: `driftsort_main` keeps a 4 KiB scratch
   buffer on the stack. Three run on any stack: DNS candidate ordering (under `sys_net_dial`), the residency
   daemon's LRU pick, and a `BTreeSet<u32>` built from an iterator in the model code. `sort_unstable` has no
   such buffer.
6. **Boot-time only, large, and on the boot stack**: the IDT's `Once` (12,488 B unoptimised), the page-map
   `Once` (6,328 B), `init_cpu_scheduler` (8,488 B), `ModuleLease::plan_with` (7,448 B) and `reclaim` (6,440 B
   optimised). The IDT one also runs on each AP through `init_traps_ap`. Which stack the boot CPU and the APs
   are on at that point, and its size, is the bootloader's; not checked here.
7. **Filesystems and the log**: `NeoFsBlockCache::new` 5,896 B, `select_superblock` 5,112 B, FAT32
   `mount_readonly` 4,712 B, `BlockDeviceLogSink::rewrite_header` / `flush_locked` 4,280 B (the last is on the
   panic path too).

## A cap, proposed for the PM to decide

- **Product code generation: 4,096 B.** Nine frames are over it today; one is over 8 KiB.
- **Dev code generation: 8,192 B.** Thirteen frames are over it today (two of them inference-stack only).
  Unoptimised frames are large for reasons the source does not show, so the same number as the product
  build's would name 28 functions, many of them boot-time.
- **Exempt by rule, not by name:** a frame that is *inference stack only*.
- **Named exceptions, each with its reason, as `RECORDED_UNBOUNDED` is kept:** everything over the cap that is
  not being fixed now. From the lists above that would be, at these caps: the boot-time initialisers of point
  6; the write guard's arming (product) until someone is told to split it; the stable sorts (dev) unless they
  become `sort_unstable`; SHA-256's block functions (a dependency).
- **Fixed, not excepted:** the three USB binds and the touchpad bring-up.
- A cap on single frames does not bound a chain: a chain of frames that are each under the cap can still be
  too deep (Seat L's hot-plug chain was measured at 29,768 B). It is the cheap first net, and the per-thread chain report (section 16.3, items 2 and 3, of the
  OT-134 note) is the second.
