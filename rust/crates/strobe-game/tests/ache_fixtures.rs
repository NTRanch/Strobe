//! G1 fixture generator for the ache-side gate: runs the chart
//! through the real sim with `ToySlot::Ache` against a fake
//! `ache.game/v1` listener and writes the captured lines as
//! JSONL fixtures.
//!
//! Regenerate (on the host that should own the fixtures):
//!   STROBE_G1_FIXTURE_DIR=<dir> \
//!     cargo test -p strobe-game --test ache_fixtures -- --ignored
//! Default output dir: `$HOME/workspace/openble-ache-study-20261203/g1`.
//! The clock is tick-derived (a counter, +125 per event), so two
//! runs are byte-identical.
//!
//! Tier provenance: tier 1 via three `listen-with-her` actions
//! (the d6 rig's route); tier 4 by climbing the authored ladder
//! in one session — tier-0 listens, tier-1 `echo-her-phrase`,
//! then tier-2 `the-voice-gives-a-task` (legal at tier 3 too)
//! until her corruption crosses the tier-4 threshold (80) and
//! `session_tier()` reports 4. The chart then runs with every
//! note answered on the beat.

mod common;

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use strobe_ache::{AcheConfig, AcheToyOutput};
use strobe_game::analytics::NullEventSink;
use strobe_game::sim::{AppConfig, SimInput, ToySlot, build_app, run_ticks};

use common::{act, core, input, load_data, settings};

/// One full chart of patterns: 128 samples / 8 per pattern.
const EXPECTED_LINES: usize = 128;

fn fixture_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("STROBE_G1_FIXTURE_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var("HOME").expect("HOME");
    PathBuf::from(home).join("workspace/openble-ache-study-20261203/g1")
}

/// A fake ache endpoint recording every line it receives.
struct FakeAche {
    dir: PathBuf,
    lines: Arc<Mutex<Vec<String>>>,
}

impl FakeAche {
    fn start(tag: &str) -> FakeAche {
        let dir =
            std::env::temp_dir().join(format!("strobe-g1-fixture-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let listener = UnixListener::bind(dir.join("ache-game.sock")).expect("bind fake ache");
        let lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    if let Ok(mut sink) = sink.lock() {
                        sink.push(line);
                    }
                }
            }
        });
        FakeAche { dir, lines }
    }

    fn wait_for_lines(&self, count: usize) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let lines = self.lines.lock().expect("lines").clone();
            if lines.len() >= count {
                return lines;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {count} lines, got {}",
                lines.len()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for FakeAche {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Run one chart at the tier the `climb` closure reaches, with
/// every note answered on the beat; return the first
/// [`EXPECTED_LINES`] captured ache lines.
fn run_chart_fixture(tag: &str, climb: fn(&mut bevy_app::App)) -> Vec<String> {
    let fake = FakeAche::start(tag);
    let counter = Arc::new(AtomicU64::new(1_000_000));
    let clock_counter = Arc::clone(&counter);
    let clock: Arc<dyn Fn() -> u64 + Send + Sync> =
        Arc::new(move || clock_counter.fetch_add(125, Ordering::SeqCst));
    let adapter = AcheToyOutput::with_clock(
        AcheConfig {
            socket_path: fake.dir.join("ache-game.sock"),
            source_id: "strobe".to_string(),
        },
        clock,
    );
    adapter.connect();
    adapter.set_enabled(true);
    let mut app = build_app(AppConfig {
        data: load_data(),
        settings: settings(),
        sink: Arc::new(NullEventSink),
        toy: ToySlot::Ache(adapter),
        restored: None,
        restored_save: false,
        session_id: "g1-fixture".to_string(),
        save_path: None,
    });
    input(&mut app, SimInput::GiveConsent);
    input(&mut app, SimInput::RequestSession);
    climb(&mut app);
    for beat in [2, 6, 10, 14, 18, 22, 26, 30] {
        input(
            &mut app,
            SimInput::NoteInput {
                beat,
                offset_steps: 0,
            },
        );
    }
    // Run until the worker has delivered a full chart of lines
    // (bounded; the chart is 1920 steps).
    for _ in 0..40 {
        run_ticks(&mut app, 60);
        if fake.lines.lock().expect("lines").len() >= EXPECTED_LINES {
            break;
        }
    }
    let lines = fake.wait_for_lines(EXPECTED_LINES);
    lines.into_iter().take(EXPECTED_LINES).collect()
}

fn climb_tier_1(app: &mut bevy_app::App) {
    act(app, "listen-with-her");
    act(app, "listen-with-her");
    act(app, "listen-with-her");
    assert_eq!(Some(1), core(app).session_tier());
}

fn climb_tier_4(app: &mut bevy_app::App) {
    for _ in 0..60 {
        match core(app).session_tier() {
            Some(4) => return,
            Some(0) => act(app, "listen-with-her"),
            Some(1) => act(app, "echo-her-phrase"),
            Some(2) | Some(3) => act(app, "the-voice-gives-a-task"),
            other => panic!("unexpected tier while climbing: {other:?}"),
        }
    }
    panic!(
        "tier 4 not reached; stuck at {:?}",
        core(app).session_tier()
    );
}

fn write_fixture(name: &str, lines: &[String]) {
    let dir = fixture_dir();
    std::fs::create_dir_all(&dir).expect("fixture dir");
    let mut body = lines.join("\n");
    body.push('\n');
    std::fs::write(dir.join(name), body).expect("write fixture");
}

#[test]
#[ignore = "fixture generator: writes JSONL under STROBE_G1_FIXTURE_DIR"]
fn generate_g1_fixtures() {
    let tier1 = run_chart_fixture("tier1", climb_tier_1);
    assert!(
        tier1.iter().all(|line| !line.contains("\"value\":1.0")),
        "tier-1 values stay under the 0.25 fraction"
    );
    write_fixture("strobe-chart-tier1.jsonl", &tier1);

    let tier4 = run_chart_fixture("tier4", climb_tier_4);
    write_fixture("strobe-chart-tier4.jsonl", &tier4);
}
