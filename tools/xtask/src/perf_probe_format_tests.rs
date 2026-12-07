// SPDX-License-Identifier: MPL-2.0
//! OT-128 C0: the `perf_probe` line checker, on hand-written lines.

use crate::perf_probe_format::check;

const GOOD: &str = "\
[ kernel ] boot
perf_probe start online=4 tsc_hz=2400000000
perf_probe cpus n=4 types=PPEother moved=0
perf_probe bw reduced blocks=12 of=16
perf_probe bw threads=1 want=1 centi_gbps=1234 bytes=201326592 cycles=99 cpus=0 moved=0
perf_probe bw threads=4 want=16 centi_gbps=4321 bytes=201326592 cycles=88 cpus=0,1,2,0 moved=1
perf_probe bw type=P native=0x1 cpu=0 centi_gbps=1200 cycles=77 ran_on=0 moved=0
perf_probe vnni type=P native=0x1 cpu=0 mmacs=5120 cycles=66 ran_on=0 moved=0
perf_probe vnni type=E native=0x2 cpu=2 vnni=absent bsp_reason=no_avx_vnni bsp_leaf1_ecx=0x1ffa3203 bsp_leaf7_1_eax=0x0 bsp_xcr0=0xe7
perf_probe done errors=0
perf_probe summary done=true online=4 identified=4 types=2 bw_rows=6 vnni_rows=2 errors=0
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
fn refuses_debug_formatted_cpu_lists() {
    let serial = GOOD.replace("cpus=0,1,2,0", "cpus=[0, 1, 2, 0]");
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
        "type=P native=0x1 cpu=0 mmacs",
        "native=0x1 type=P cpu=0 mmacs",
    );
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_a_non_numeric_value() {
    let serial = GOOD.replace("centi_gbps=1234", "centi_gbps=12.34");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_an_unknown_core_type() {
    let serial = GOOD.replace("types=PPEother", "types=PPX");
    assert!(check(&serial).is_err());
}

#[test]
fn refuses_hex_without_prefix() {
    let serial = GOOD.replace("bsp_xcr0=0xe7", "bsp_xcr0=e7");
    assert!(check(&serial).is_err());
}

#[test]
fn needs_a_done_line() {
    let serial = GOOD.replace("perf_probe done errors=0\n", "");
    assert!(check(&serial).unwrap_err().contains("done"));
}

#[test]
fn needs_start_first() {
    let serial = GOOD.replace("perf_probe start online=4 tsc_hz=2400000000\n", "")
        + "perf_probe start online=4 tsc_hz=1\n";
    assert!(check(&serial).is_err());
}

#[test]
fn accepts_error_rows() {
    let serial = GOOD.to_string()
        + "perf_probe bw error=nomem order=12\nperf_probe vnni type=E error=run\nperf_probe bw threads=8 error=run\n";
    assert_eq!(check(&serial), Ok(()));
}

#[test]
fn ignores_the_harness_scenario_name() {
    let serial = GOOD.to_string() + "NEO_TEST/1 event=BEGIN name=perf_probe phase=dispatch\n";
    assert_eq!(check(&serial), Ok(()));
}

#[test]
fn refuses_a_reason_with_spaces() {
    let serial = GOOD.replace("bsp_reason=no_avx_vnni", "bsp_reason=no avx");
    assert!(check(&serial).is_err());
}
