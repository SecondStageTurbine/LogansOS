// SPDX-License-Identifier: MPL-2.0
//! OT-129 rung 2b.0: what the signed-manifest verifier costs an image.
//!
//! A `no_std` static library with one exported function that does what a
//! device does: anchor a root, verify a release under it, check one artifact,
//! apply a rotation. `measure.sh` builds it for each image target with the
//! kernel's release settings, sizes it against a baseline without the
//! verifier, and runs it on a marked stack to find the stack's high-water
//! mark. Not a workspace member: it is built for targets the workspace's host
//! tools are not.
#![no_std]
extern crate alloc;
unsafe extern "C" { fn ext_alloc(size: usize, align: usize) -> *mut u8; fn ext_free(p: *mut u8); }
struct A;
unsafe impl core::alloc::GlobalAlloc for A {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 { unsafe { ext_alloc(l.size(), l.align()) } }
    unsafe fn dealloc(&self, p: *mut u8, _: core::alloc::Layout) { unsafe { ext_free(p) } }
}
#[global_allocator]
static G: A = A;
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }

/// Anchor a root, apply one rotation, verify a release, check one artifact.
#[cfg(feature = "verify")]
#[unsafe(no_mangle)]
pub extern "C" fn probe(root: *const u8, root_len: usize, rot: *const u8, rot_len: usize,
    rel: *const u8, rel_len: usize, art: *const u8, art_len: usize, lowest: usize) -> i32 {
    use signed_manifest_core::verify::{Device, TrustedRoot, verify_release};
    use signed_manifest_core::StackBounds;
    let s = |p, l| unsafe { core::slice::from_raw_parts(p, l) };
    let stack = StackBounds::from_lowest_address(lowest);
    let Ok(anchor) = TrustedRoot::anchor(s(root, root_len), stack) else { return 1 };
    let mut product = [0u8; 16]; product[..8].copy_from_slice(b"logansos");
    let mut platform = [0u8; 16]; platform[..11].copy_from_slice(b"x86_64-uefi");
    let device = Device { product: &product, platform: &platform, installed_release_key_version: 1, installed_sequence: 5, policy_epoch: 1 };
    let Ok(release) = verify_release(&anchor, s(rel, rel_len), &device, None, stack) else { return 3 };
    if release.check_artifact(signed_manifest_core::release::ArtifactKind::Kernel, b"kernel", s(art, art_len)).is_err() { return 4 }
    let Ok(_next) = anchor.advance(s(rot, rot_len), stack) else { return 2 };
    0
}

#[cfg(not(feature = "verify"))]
#[unsafe(no_mangle)]
pub extern "C" fn probe(a: usize) -> usize { alloc::vec![0u8; a].len() }
