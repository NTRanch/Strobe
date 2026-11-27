# Benchmarks

Machine: primo, 13th Gen Intel Core i7-13620H, 16 threads, 62 GiB RAM; cargo 1.100.0 (Arch rust 1:1.100.0-1).
Harness: hand-rolled on `std::time` (`benches/hot_paths.rs`, `harness = false`), zero new dependencies. Benches run in the bench (release) profile; examples run in the dev profile.
Load caveat: primo was under heavy multi-lane load when these numbers were measured (2026-11-27 night). Treat every number as a baseline, not a peak figure.


Workload definitions (crate: `strobe-core`, the pure deterministic game core; the Bevy game crate is not benched — it only builds a windowed app):

- `session_apply_action`: fixed profile (frequency center 0.5), 600 kink-aligned tier-0 actions cycling the four response tracks, repeated 201 times.
- `progression_stage_for_count`: `Progression::stage_for_count` over counts 0..100,000.
- `twin_run_determinism`: two full 600-step runs plus a hash compare (the bench hashes a subset of the example's state fields, so its hash differs from the example's by design).

Measured (2026-11-27):

- session_apply_action: 120,600 steps in 4.46 ms — **37.0 ns/step**
- progression_stage_for_count: 100,000 inputs in 202.8 µs — **2.0 ns/op**
- twin_run_determinism: 2×600 steps in 41.0 µs, hashes equal

Example (`examples/headless_run.rs`): `steps=600 hash=c1ee6470f50c9460`, identical on re-run.
