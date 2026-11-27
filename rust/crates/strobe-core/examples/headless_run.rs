//! Headless run: demonstrates strobe-core's deterministic session sim — a fixed profile, 600 kink-aligned tier-0 actions cycling the four response tracks, printing the step count and an FNV-1a hash of the final session state. Expected output: one line `steps=600 hash=<16 hex digits>`; running it twice prints identical hashes.
use strobe_core::{
    HeroineProfile, HeroineState, KinkVectorKind, ResponseTrack, Session, SessionAction,
};

/// Fixed workload length, in applied actions.
const STEPS: usize = 600;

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
    material.extend_from_slice(&session.response_peak().to_bits().to_le_bytes());
    material.extend_from_slice(&session.corruption().to_bits().to_le_bytes());
    material.extend_from_slice(&session.composure_strain().to_bits().to_le_bytes());
    material.extend_from_slice(&session.current_tier().to_le_bytes());
    Ok(fnv1a(&material))
}

fn main() {
    match run_once() {
        Ok(hash) => println!("steps={STEPS} hash={hash:016x}"),
        Err(e) => {
            eprintln!("headless_run failed: {e}");
            std::process::exit(1);
        }
    }
}
