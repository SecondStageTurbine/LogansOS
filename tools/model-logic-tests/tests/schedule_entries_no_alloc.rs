// SPDX-License-Identifier: MPL-2.0
//! OT-128 (relay 667 F1): the decode reserve reads a model's layer schedule
//! with `schedule_entries`, in place. This binary counts every heap
//! allocation and checks that reading the whole schedule, from both a v3
//! file and a v1/v2 file (the synthesized homogeneous schedule), makes none,
//! and that it gives the same entries as `resolve_schedule`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

extern crate alloc;

#[allow(dead_code)]
#[path = "../../../kernel/src/ai/model_logic.rs"]
mod model_logic;

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn entries_without_allocating(bytes: &[u8]) -> (Vec<model_logic::LayerEntry>, usize) {
    let validated = model_logic::validate_neom(bytes).expect("fixture validates");
    let config = model_logic::derive_model_config(bytes, &validated)
        .expect("config derives")
        .expect("fixture has a config");
    let resolved = model_logic::resolve_schedule(bytes, &validated.header, config.layer_count)
        .expect("schedule resolves");
    // Room for the copy, made before counting starts.
    let mut read = Vec::with_capacity(config.layer_count);

    let before = ALLOCATIONS.load(Ordering::SeqCst);
    let entries = model_logic::schedule_entries(bytes, &validated.header, config.layer_count)
        .expect("entries read");
    for i in 0..entries.len() {
        read.push(entries.get(i).expect("entry reads"));
    }
    let out_of_range = entries.get(entries.len()).is_err();
    let allocations = ALLOCATIONS.load(Ordering::SeqCst) - before;

    assert!(out_of_range, "an index past the end is refused");
    assert_eq!(read, resolved.layers, "same entries as resolve_schedule");
    (read, allocations)
}

#[test]
fn schedule_entries_reads_v3_and_synthesized_schedules_without_allocating() {
    let v3 = include_bytes!("../../../kernel/src/ai/fixtures/gdn_reserve_kat.neom");
    let (entries, allocations) = entries_without_allocating(v3);
    assert_eq!(entries.len(), 3);
    assert_eq!(allocations, 0, "v3 schedule read allocated");

    let v2 = include_bytes!("../../../kernel/src/ai/fixtures/kv_persist_kat.neom");
    let (entries, allocations) = entries_without_allocating(v2);
    assert_eq!(entries.len(), 1);
    assert_eq!(allocations, 0, "synthesized schedule read allocated");
}
