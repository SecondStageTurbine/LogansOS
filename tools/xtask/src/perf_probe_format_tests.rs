// SPDX-License-Identifier: MPL-2.0
//! OT-128 C0: the `perf_probe` line checker, on hand-written lines.

use crate::perf_probe_format::check;

const GOOD: &str = "\
[ kernel ] boot
perf_probe start reported=4 admitted_at_start=4 admitted_cpus=0,1,2,3 tsc_hz=2400000000 tsc_invariant=1 tsc_rate=pit_calibrated
perf_probe run=0 begin kernel=identify targets=0,1,2,3 size=0
perf_probe run=0 cpu=0 type=P native=0x1 leaf1a=1 l3=1 hybrid=1 ran_on=0
perf_probe run=0 cpu=1 type=E native=0x2 leaf1a=1 l3=0 hybrid=1 ran_on=1
perf_probe run=0 cpu=2 type=? native=0x0 leaf1a=0 l3=0 hybrid=0 ran_on=0
perf_probe run=0 cpus n=4 identified=3 ids=2 steals=1
perf_probe bw buffer blocks=12 of=16 bytes=201326592
perf_probe run=1 begin kernel=bw_warmup targets=0,1,2,3 size=201326592
perf_probe run=2 begin kernel=bw targets=0,1,2,3 size=201326592
perf_probe run=2 bw threads=4 want=16 bytes=201326592 cycles=88 centi_gbps=4321 ran_on=0,1,2,0 moved=1 steals=1
perf_probe run=5 bw type=E native=0x2 cpu=1 bytes=201326592 cycles=77 centi_gbps=na ran_on=1 moved=0 steals=0
perf_probe run=6 begin kernel=vnni targets=1 size=20000000
perf_probe run=6 vnni type=E native=0x2 cpu=1 status=no_avx_vnni iters=20000000 cycles=0 mmacs=na ran_on=1 moved=0 steals=0
perf_probe run=7 vnni type=P native=0x1 cpu=0 status=ok iters=20000000 cycles=66 mmacs=5120 ran_on=0 moved=0 steals=0
perf_probe done errors=0
perf_probe leg_targets cpus=0,1,2,3 held=3
perf_probe legs steal=stolen_unit_on_caller busy=refused_no_inline
perf_probe grace grace_cycles=1000000 steal_decided_at=1000312 spins=4120 spin_grace=2000000
perf_probe summary done=true admitted_at_start=4 identified=3 ids=2 bw_rows=6 vnni_rows=2 errors=0
";

#[test]
fn accepts_every_shape() {
    assert_eq!(check(GOOD), Ok(()));
}

#[test]
fn accepts_a_prefixed_line() {
    let serial = GOOD.replace("perf_probe done errors=0", "[fb] perf_probe done errors=0");
    assert_eq!(check(&serial), Ok(()));
}

#[test]
fn ignores_the_harness_scenario_name() {
    let serial = GOOD.to_string() + "NEO_TEST/1 event=BEGIN name=perf_probe phase=dispatch\n";
    assert_eq!(check(&serial), Ok(()));
}

#[test]
fn accepts_error_and_skip_rows() {
    let serial = GOOD.to_string()
        + "perf_probe run=9 error=busy\n\
           perf_probe bw error=nomem\n\
           perf_probe bw skip reason=nomem got_blocks=2 min_blocks=4 block_bytes=16777216\n";
    assert_eq!(check(&serial), Ok(()));
}

#[test]
fn refuses_debug_formatted_cpu_lists() {
    let serial = GOOD.replace("ran_on=0,1,2,0", "ran_on=[0, 1, 2, 0]");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_a_missing_field() {
    let serial = GOOD.replace(" want=16", "");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_a_reordered_field() {
    let serial = GOOD.replace(
        "type=P native=0x1 cpu=0 status",
        "native=0x1 type=P cpu=0 status",
    );
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_a_non_numeric_value() {
    let serial = GOOD.replace("centi_gbps=4321", "centi_gbps=43.21");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_na_where_a_number_is_required() {
    let serial = GOOD.replace("cycles=88", "cycles=na");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_a_bad_run_id() {
    let serial = GOOD.replace("run=6 vnni", "run=x vnni");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_an_unknown_core_type() {
    let serial = GOOD.replace(
        "cpu=1 type=E native=0x2 leaf1a",
        "cpu=1 type=X native=0x2 leaf1a",
    );
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_hex_without_prefix() {
    let serial = GOOD.replace("native=0x2 cpu=1 bytes", "native=2 cpu=1 bytes");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_a_non_bit_flag() {
    let serial = GOOD.replace("l3=1 hybrid=1 ran_on=0", "l3=2 hybrid=1 ran_on=0");
    assert!(check(&serial).is_err());
}

#[test]
fn needs_a_done_line() {
    let serial = GOOD.replace("perf_probe done errors=0\n", "");
    assert!(check(&serial).unwrap_err().contains("done"));
}

#[test]
fn needs_begin_lines() {
    let serial: String = GOOD
        .lines()
        .filter(|l| !l.contains(" begin "))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(check(&serial).unwrap_err().contains("begin"));
}

#[test]
fn needs_start_first() {
    let serial = GOOD.replace(
        "perf_probe start reported=4 admitted_at_start=4 admitted_cpus=0,1,2,3 tsc_hz=2400000000 tsc_invariant=1 tsc_rate=pit_calibrated\n",
        "",
    ) + "perf_probe start reported=4 admitted_at_start=3 admitted_cpus=0,1,3 tsc_hz=1 tsc_invariant=0 tsc_rate=not_invariant\n";
    assert!(check(&serial).is_err());
}

#[test]
fn rejects_the_old_census_key() {
    // Relay 749 1b: the start line names its CPU set as a snapshot.
    let serial = GOOD.replace("admitted_at_start=4 admitted_cpus=0,1,2,3 ", "admitted=4 ");
    assert!(check(&serial).is_err());
}
