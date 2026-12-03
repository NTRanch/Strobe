//! The D6 ceiling gate, re-based on scene values (SPEC-BEVY
//! §8.2 / §4 criterion 7, G1): across the full chart, every scene
//! value respects the tier fraction — Strobe's authored content
//! law (curve × tier fraction) — and a miss is a short, low thud,
//! never absent output. There is no in-game clamp below the tier
//! fraction any more: the player ceiling lives in ache's
//! operator config, and the planted control at the bottom proves
//! a full-tier envelope leaves Strobe at exactly 1.0, unmodified.

mod common;

use strobe_game::chart::THUD_CURVE;
use strobe_game::sim::run_ticks;
use strobe_game::sim::{SimInput, ToyEvent};

use common::{act, core, input, rig_with, settings};

fn chart_rig() -> common::Rig {
    let mut settings = settings();
    settings.record_readout_history = true;
    rig_with(settings)
}

/// Play a session to tier 1, then run the whole chart with the
/// given note inputs pre-registered.
fn run_chart(rig: &mut common::Rig, note_beats: &[u32]) {
    input(&mut rig.app, SimInput::RequestSession);
    act(&mut rig.app, "listen-with-her");
    act(&mut rig.app, "listen-with-her");
    act(&mut rig.app, "listen-with-her");
    assert_eq!(Some(1), core(&rig.app).session_tier());
    for beat in note_beats {
        input(
            &mut rig.app,
            SimInput::NoteInput {
                beat: *beat,
                offset_steps: 0,
            },
        );
    }
    // 32 beats × 60 steps, plus slack for the final pattern flush.
    run_ticks(&mut rig.app, 2100);
}

/// Climb the authored ladder to tier 4 in one session: tier-0,
/// tier-1, then tier-2 actions (legal at tier 3 too) until her
/// corruption crosses the tier-4 threshold (80).
fn climb_to_tier_4(rig: &mut common::Rig) {
    input(&mut rig.app, SimInput::RequestSession);
    for _ in 0..60 {
        match core(&rig.app).session_tier() {
            Some(4) => return,
            Some(0) => act(&mut rig.app, "listen-with-her"),
            Some(1) => act(&mut rig.app, "echo-her-phrase"),
            Some(2) | Some(3) => act(&mut rig.app, "the-voice-gives-a-task"),
            other => panic!("unexpected tier while climbing: {other:?}"),
        }
    }
    panic!(
        "tier 4 not reached; stuck at {:?}",
        core(&rig.app).session_tier()
    );
}

#[test]
fn full_chart_at_tier_1_never_exceeds_the_tier_fraction() {
    let mut rig = chart_rig();
    run_chart(&mut rig, &[2, 6, 10, 14, 18, 22, 26, 30]);
    let core = core(&rig.app);
    assert!(!core.readout_history.is_empty());
    // Tier 1 fraction: 1/4 = 0.25. Every scene value respects
    // it, and the peak actually reaches it (the fraction is
    // authored, not clamped into: the envelope peaks at curve
    // 1.0, and 1.0 × 0.25 = 0.25 exactly).
    assert!(
        core.readout_history.iter().all(|(_, scene)| *scene <= 0.25),
        "history max: {:?}",
        core.readout_history
            .iter()
            .map(|(_, s)| s)
            .fold(0.0_f64, |peak, &value| f64::max(peak, value))
    );
    assert!(
        core.readout_history.iter().any(|(_, s)| *s == 0.25),
        "the envelope peak reaches the tier fraction exactly"
    );
    // The wire agrees: no pattern value exceeds the fraction.
    let log = rig.toy_log.lock().expect("toy log");
    assert!(log.iter().any(|e| matches!(e, ToyEvent::Pattern(..))));
    for event in log.iter() {
        if let ToyEvent::Pattern(values, step_ms) = event {
            assert!(values.iter().all(|v| *v <= 0.25), "pattern: {values:?}");
            assert_eq!(125, *step_ms, "pattern step is the authored 125 ms");
            assert_eq!(8, values.len());
        }
    }
}

#[test]
fn a_miss_is_a_short_low_thud_never_silence() {
    let mut rig = chart_rig();
    // Beat 22 gets no input: it resolves as a miss.
    run_chart(&mut rig, &[2, 6, 10, 14, 18, 26, 30]);
    let core = core(&rig.app);
    // Thud arithmetic, verified against the code: the thud curve
    // (0.25) × the tier-1 fraction (0.25) = 0.0625 exactly.
    let thud_steps: Vec<f64> = core
        .readout_history
        .iter()
        .filter(|(curve, _)| (*curve - THUD_CURVE).abs() < 1e-12)
        .map(|(_, scene)| *scene)
        .collect();
    assert!(!thud_steps.is_empty(), "the miss produced a thud burst");
    assert!(
        thud_steps.iter().all(|s| *s == 0.0625),
        "the thud is THUD_CURVE × tier fraction = 0.0625: {thud_steps:?}"
    );
    assert!(
        thud_steps.len() <= 24,
        "the thud is short (<= 2 bursts of 12 steps): {}",
        thud_steps.len()
    );
}

#[test]
fn planted_control_tier_4_envelope_peak_leaves_at_exactly_one() {
    // Planted control (G1): at tier 4 with the master on, the
    // envelope peak emits value 1.0 unmodified — no in-game clamp
    // exists below ache. If any ceiling arithmetic ever sneaks
    // back into Strobe's output path, this test catches it.
    let mut rig = chart_rig();
    climb_to_tier_4(&mut rig);
    assert_eq!(Some(4), core(&rig.app).session_tier());
    for beat in [2, 6, 10, 14, 18, 22, 26, 30] {
        input(
            &mut rig.app,
            SimInput::NoteInput {
                beat,
                offset_steps: 0,
            },
        );
    }
    run_ticks(&mut rig.app, 2100);
    let core = core(&rig.app);
    assert!(
        core.readout_history.iter().any(|(_, s)| *s == 1.0),
        "the tier-4 envelope peak is exactly 1.0; max: {:?}",
        core.readout_history
            .iter()
            .map(|(_, s)| s)
            .fold(0.0_f64, |peak, &value| f64::max(peak, value))
    );
    let log = rig.toy_log.lock().expect("toy log");
    assert!(log.iter().any(|e| matches!(e, ToyEvent::Pattern(..))));
}
