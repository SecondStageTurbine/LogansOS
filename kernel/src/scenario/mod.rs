// SPDX-License-Identifier: MPL-2.0
//! Scenario-visible status hooks.

pub mod phase_indicator;

pub use phase_indicator::ScenarioPhase;

pub fn phase(phase: ScenarioPhase) {
    // OT-134 F0: the indicator is drawn under the framebuffer lock, which
    // the code that faulted may hold. After a fatal report begins the
    // verdict is the serial line; nothing is drawn.
    // Relay 1069 item 1: the same on a CPU in a terminal trap that sets no
    // flag (the NMI): its test tail comes through here.
    #[cfg(not(feature = "fatal-report-flushes"))]
    if crate::log::fatal_report_begun() || crate::log::terminal_cpu_never_flushes() {
        return;
    }
    phase_indicator::set_phase(phase);
    crate::log::flush();
}
