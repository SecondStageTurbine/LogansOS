// SPDX-License-Identifier: MPL-2.0
//! The ordered-checks audit's fixes (`Plans/AUDIT-2026-12-07-cross-process-ordered-checks.md`,
//! R1-R7): for each, the order the old check rejected (one process's line
//! reaching the serial before the other's, with nothing wrong) now passes,
//! and a real defect the old check caught still fails.

use crate::{
    ARTHUR_YIELD, COMPOSITOR_GREETING, COMPOSITOR_SLICE_A_LINES,
    DESKTOP_APPS_ARTHUR_HANG_BOOT_HID_STEPS, DESKTOP_APPS_ARTHUR_YIELD_HANG_BOOT_HID_STEPS,
    DESKTOP_WINDOWS_ARTHUR_HANG_BOOT_HID_STEPS, FULL_ROUND_LINES, FULL_ROUND_PRESS,
    HOME_ROUND_LINES, INTRO_ROUND_LINES, MotionProfile, WINDOWS_ARTHUR_HANG_LINES,
    WINDOWS_ARTHUR_REMOVED, WM_HOLD, YIELD_HANG_LINES, YIELD_HANG_PROBE_FRONT, forwards_paired,
    lens_round_lines, sequence_in, split_sequence, yields_answered,
};

/// The serial a passing run prints, in the list's own order.
fn serial(lines: &[&str]) -> String {
    lines.join("\n")
}

/// `lines` with the first `line` moved to just after the first `after`.
fn moved_after<'a>(lines: &[&'a str], line: &str, after: &str) -> Vec<&'a str> {
    let mut out: Vec<&str> = lines.to_vec();
    let from = out.iter().position(|l| *l == line).expect("line");
    let l = out.remove(from);
    let to = out.iter().position(|x| *x == after).expect("after") + 1;
    out.insert(to, l);
    out
}

/// `lines` without the first `line`.
fn without<'a>(lines: &[&'a str], line: &str) -> Vec<&'a str> {
    let mut out = lines.to_vec();
    let at = out.iter().position(|l| *l == line).expect("line");
    out.remove(at);
    out
}

/// The full check each fix's call site makes, R1-R3 and the Lens's.
fn yield_checks(lines: &[&str], text: &str) -> Result<(), String> {
    split_sequence(text, lines, &[ARTHUR_YIELD])?;
    yields_answered(text)
}

#[test]
fn sequence_in_names_the_first_missing_line() {
    assert_eq!(sequence_in("a\nb\nc", &["a", "c"]), Ok(()));
    assert_eq!(sequence_in("c\na", &["a", "c"]), Err("c"));
    assert_eq!(sequence_in("a", &["a", "a"]), Err("a"));
}

/// R1: Home's round. The WM's hold lines reach the serial before Arthur's
/// yield: the old order rejects it, the split passes it.
#[test]
fn home_round_yield_after_the_hold_passes() {
    let flipped = moved_after(HOME_ROUND_LINES, ARTHUR_YIELD, WM_HOLD);
    let text = serial(&flipped);
    assert!(
        sequence_in(&text, HOME_ROUND_LINES).is_err(),
        "the old check rejected this order"
    );
    assert_eq!(yield_checks(HOME_ROUND_LINES, &text), Ok(()));
    assert_eq!(
        yield_checks(HOME_ROUND_LINES, &serial(HOME_ROUND_LINES)),
        Ok(())
    );
}

#[test]
fn home_round_defects_still_fail() {
    // Arthur never yields.
    let text = serial(&without(HOME_ROUND_LINES, ARTHUR_YIELD));
    assert!(yield_checks(HOME_ROUND_LINES, &text).is_err());
    // The WM never holds him.
    let text = serial(&without(HOME_ROUND_LINES, WM_HOLD));
    assert!(yield_checks(HOME_ROUND_LINES, &text).is_err());
    // Arthur yields only after his resumed line: out of his own order.
    let text = serial(&moved_after(
        HOME_ROUND_LINES,
        ARTHUR_YIELD,
        "DESKTOP arthur line=again",
    ));
    assert!(yield_checks(HOME_ROUND_LINES, &text).is_err());
    // The WM resumes him before it holds him: out of the WM's order.
    let text = serial(&moved_after(
        HOME_ROUND_LINES,
        WM_HOLD,
        "DESKTOP home resume client=arthur intent_bytes=005",
    ));
    assert!(yield_checks(HOME_ROUND_LINES, &text).is_err());
}

/// R2: the intro's round, as R1.
#[test]
fn intro_round_yield_after_the_hold_passes_and_defects_fail() {
    let text = serial(&moved_after(INTRO_ROUND_LINES, ARTHUR_YIELD, WM_HOLD));
    assert!(sequence_in(&text, INTRO_ROUND_LINES).is_err());
    assert_eq!(yield_checks(INTRO_ROUND_LINES, &text), Ok(()));
    let text = serial(&without(INTRO_ROUND_LINES, ARTHUR_YIELD));
    assert!(yield_checks(INTRO_ROUND_LINES, &text).is_err());
    let text = serial(&without(
        INTRO_ROUND_LINES,
        "DESKTOP view switch=hold residue_pixels=0",
    ));
    assert!(yield_checks(INTRO_ROUND_LINES, &text).is_err());
}

/// The full check `desktop_full_boot` makes (R3 and R4).
fn full_checks(text: &str) -> Result<(), String> {
    split_sequence(text, FULL_ROUND_LINES, &[ARTHUR_YIELD, FULL_ROUND_PRESS])?;
    yields_answered(text)?;
    forwards_paired(text)
}

/// R3 and R4: the yield after the hold, and Arthur's press before the WM's
/// forward line, together.
#[test]
fn full_round_flipped_lines_pass() {
    let forward = "DESKTOP pointer forward client=arthur phase=down local=564,264";
    let flipped = moved_after(FULL_ROUND_LINES, ARTHUR_YIELD, WM_HOLD);
    let flipped = moved_after(&flipped, forward, FULL_ROUND_PRESS);
    let text = serial(&flipped);
    assert!(sequence_in(&text, FULL_ROUND_LINES).is_err());
    assert_eq!(full_checks(&text), Ok(()));
    assert_eq!(full_checks(&serial(FULL_ROUND_LINES)), Ok(()));
}

#[test]
fn full_round_defects_still_fail() {
    // The press never reaches Arthur.
    assert!(full_checks(&serial(&without(FULL_ROUND_LINES, FULL_ROUND_PRESS))).is_err());
    // It reaches him at another point.
    let moved: Vec<String> = FULL_ROUND_LINES
        .iter()
        .map(|l| {
            l.replace(
                "buttons=1 phase=1 local=564,264",
                "buttons=1 phase=1 local=564,265",
            )
        })
        .collect();
    let moved: Vec<&str> = moved.iter().map(String::as_str).collect();
    assert!(full_checks(&serial(&moved)).is_err());
    // It reaches him twice.
    let mut twice = FULL_ROUND_LINES.to_vec();
    let at = twice.iter().position(|l| *l == FULL_ROUND_PRESS).unwrap();
    twice.insert(at, FULL_ROUND_PRESS);
    assert!(full_checks(&serial(&twice)).is_err());
    // His release comes before his press: out of Arthur's order.
    let text = serial(&moved_after(
        FULL_ROUND_LINES,
        FULL_ROUND_PRESS,
        "DESKTOP arthur pointer buttons=0 phase=3 local=564,264",
    ));
    assert!(full_checks(&text).is_err());
    // No yield.
    assert!(full_checks(&serial(&without(FULL_ROUND_LINES, ARTHUR_YIELD))).is_err());
}

/// R5: Arthur's `surface_resident` reaches the serial before the
/// compositor's greeting.
#[test]
fn compositor_greeting_after_surface_resident_passes() {
    let resident = "SHOWCASE memory stage=surface_resident used_bytes=";
    let flipped = moved_after(COMPOSITOR_SLICE_A_LINES, COMPOSITOR_GREETING, resident);
    let text = serial(&flipped);
    assert!(sequence_in(&text, COMPOSITOR_SLICE_A_LINES).is_err());
    assert_eq!(
        split_sequence(&text, COMPOSITOR_SLICE_A_LINES, &[COMPOSITOR_GREETING]),
        Ok(())
    );
}

#[test]
fn compositor_defects_still_fail() {
    let check = |lines: &[&str]| {
        split_sequence(
            &serial(lines),
            COMPOSITOR_SLICE_A_LINES,
            &[COMPOSITOR_GREETING],
        )
    };
    // No greeting.
    assert!(check(&without(COMPOSITOR_SLICE_A_LINES, COMPOSITOR_GREETING)).is_err());
    // The greeting after the model is resident: out of the compositor's order.
    assert!(
        check(&moved_after(
            COMPOSITOR_SLICE_A_LINES,
            COMPOSITOR_GREETING,
            "SHOWCASE model resident with_compositor=true source=neofs",
        ))
        .is_err()
    );
    // Arthur's footprint before his surface is resident: out of his order.
    assert!(
        check(&moved_after(
            COMPOSITOR_SLICE_A_LINES,
            "SHOWCASE memory stage=surface_resident used_bytes=",
            "SHOWCASE footprint discriminator=model-plus-compositor source=qwen2.5-0.5b",
        ))
        .is_err()
    );
}

/// The Lens round (keyboard variant): both yields after their holds.
#[test]
fn lens_round_yields_after_holds_pass_and_defects_fail() {
    let lines = lens_round_lines(false, false, None).expect("lens lines");
    assert_eq!(lines.iter().filter(|l| **l == ARTHUR_YIELD).count(), 2);
    // Move each yield past the hold that follows it.
    let mut flipped: Vec<&str> = Vec::new();
    let mut pending = None;
    for l in &lines {
        if *l == ARTHUR_YIELD {
            pending = Some(*l);
            continue;
        }
        flipped.push(l);
        if *l == WM_HOLD
            && let Some(y) = pending.take()
        {
            flipped.push(y);
        }
    }
    let text = serial(&flipped);
    assert!(sequence_in(&text, &lines).is_err());
    assert_eq!(yield_checks(&lines, &text), Ok(()));
    // The second hold missing.
    let at = lines.iter().rposition(|l| *l == WM_HOLD).unwrap();
    let mut one_hold = lines.clone();
    one_hold.remove(at);
    assert!(yield_checks(&lines, &serial(&one_hold)).is_err());
    // The motion variants insert their hold line before the hold; the split
    // keeps it.
    let motion = lens_round_lines(false, false, Some(MotionProfile::Full)).expect("motion");
    let text = serial(&moved_after(&motion, ARTHUR_YIELD, WM_HOLD));
    assert_eq!(yield_checks(&motion, &text), Ok(()));
}

/// R6 and R7: the key now waits for the line that shows the probe app holds
/// the route, and that line is the one the sequence requires right before the
/// key's `PROBEAPP` line, so the order is the harness's.
#[test]
fn hang_keys_wait_for_the_receiver() {
    for (steps, prompt, lines) in [
        (
            DESKTOP_APPS_ARTHUR_YIELD_HANG_BOOT_HID_STEPS,
            YIELD_HANG_PROBE_FRONT,
            YIELD_HANG_LINES,
        ),
        (
            DESKTOP_WINDOWS_ARTHUR_HANG_BOOT_HID_STEPS,
            WINDOWS_ARTHUR_REMOVED,
            WINDOWS_ARTHUR_HANG_LINES,
        ),
    ] {
        let last = steps.last().expect("steps");
        assert_eq!(last.prompt, prompt);
        assert_eq!(last.command, b"a");
        let prompt = std::str::from_utf8(prompt).unwrap();
        let key = lines
            .iter()
            .position(|l| *l == "PROBEAPP key code=4 count=1")
            .expect("the key is still required");
        assert_eq!(
            lines[key - 1],
            prompt,
            "the key's prompt is its line's predecessor"
        );
        // The key before its prompt still fails the sequence.
        let text = serial(&moved_after(lines, prompt, "PROBEAPP key code=4 count=1"));
        assert!(sequence_in(&text, lines).is_err());
    }
    // `desktop_apps_arthur_hang_boot` keeps its steps: there the probe app is
    // already in front and `arthur failed` is the line before its key.
    assert_eq!(
        DESKTOP_APPS_ARTHUR_HANG_BOOT_HID_STEPS
            .last()
            .unwrap()
            .prompt,
        b"DESKTOP apps arthur failed code=24"
    );
}

/// `split_sequence` refuses a racing line that isn't in the sequence, so a
/// renamed line can't silently drop its check.
#[test]
fn a_racing_line_must_be_in_the_sequence() {
    assert!(split_sequence("a", &["a"], &[ARTHUR_YIELD]).is_err());
}
