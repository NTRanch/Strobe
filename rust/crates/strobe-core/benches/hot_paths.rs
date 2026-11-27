//! Hot-path benchmarks for strobe-core (hand-rolled, std::time only, no new dependencies): session action application at the fixed 600-step workload, the progression stage mapping, and the determinism twin-run cost.
use std::time::Instant;
use strobe_core::{
    HeroineProfile, HeroineState, KinkVectorKind, Progression, ResponseTrack, Session,
    SessionAction,
};

/// Fixed workload length, in applied actions.
const STEPS: usize = 600;
/// Repetitions of the session workload per timing sample.
const REPS: usize = 201;
/// Inputs swept through the progression mapping per timing sample.
const PROGRESSION_INPUTS: i32 = 100_000;

/// FNV-1a 64-bit hash: deterministic across runs and platforms.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn run_once() -> Result<u64, Box<dyn std::error::Error>> {
    let profile = HeroineProfile::new(
        "bench-heroine",
        KinkVectorKind::HiddenDesire,
        0.5,
        "desire",
        "block",
        &[],
    )?;
    let mut state = HeroineState::new("bench-heroine")?;
    let mut session = Session::new(&profile, &state)?;
    for i in 0..STEPS {
        let track = ResponseTrack::ALL[i % ResponseTrack::ALL.len()];
        let action = SessionAction::new(track, 0, true, false, false, 0.5)?;
        session.apply_action(&mut state, action)?;
    }
    let mut material = Vec::new();
    material.extend_from_slice(&session.response().to_bits().to_le_bytes());
    material.extend_from_slice(&session.corruption().to_bits().to_le_bytes());
    material.extend_from_slice(&session.current_tier().to_le_bytes());
    Ok(fnv1a(&material))
}

fn main() {
    // Workload 1: session steps.
    let start = Instant::now();
    let mut checksum: u64 = 0;
    for _ in 0..REPS {
        match run_once() {
            Ok(h) => checksum ^= h,
            Err(e) => {
                eprintln!("bench failed: {e}");
                std::process::exit(1);
            }
        }
    }
    let elapsed = start.elapsed();
    let total_steps = (STEPS * REPS) as f64;
    println!(
        "session_apply_action: {} steps in {:?} ({:.1} ns/step, checksum {:016x})",
        total_steps as usize,
        elapsed,
        elapsed.as_nanos() as f64 / total_steps,
        checksum
    );

    // Workload 2: progression mapping.
    let start = Instant::now();
    let mut stage_sum: i64 = 0;
    for count in 0..PROGRESSION_INPUTS {
        stage_sum += i64::from(Progression::stage_for_count(count).discriminant());
    }
    let elapsed = start.elapsed();
    println!(
        "progression_stage_for_count: {} inputs in {:?} ({:.1} ns/op, stage_sum {})",
        PROGRESSION_INPUTS,
        elapsed,
        elapsed.as_nanos() as f64 / f64::from(PROGRESSION_INPUTS),
        stage_sum
    );

    // Workload 3: determinism twin-run (two full runs + hash compare).
    let start = Instant::now();
    let first = run_once();
    let second = run_once();
    let elapsed = start.elapsed();
    match (first, second) {
        (Ok(a), Ok(b)) => println!(
            "twin_run_determinism: 2x{} steps in {:?}, hashes_equal={} hash={:016x}",
            STEPS,
            elapsed,
            a == b,
            a
        ),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("bench failed: {e}");
            std::process::exit(1);
        }
    }
}
