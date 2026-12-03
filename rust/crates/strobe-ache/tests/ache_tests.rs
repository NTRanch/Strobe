//! strobe-ache gate tests: the wire bytes, the stop priority,
//! the local mirror, and the strictly-increasing timestamp law,
//! all against a fake Unix listener in a temp dir (no ache, no
//! device).

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use strobe_ache::{AcheConfig, AcheToyOutput};
use strobe_core::ToyOutput;

/// A fake ache endpoint: accepts connections and records every
/// line it receives.
struct FakeAche {
    dir: PathBuf,
    lines: Arc<Mutex<Vec<String>>>,
}

impl FakeAche {
    fn start(tag: &str) -> FakeAche {
        let dir =
            std::env::temp_dir().join(format!("strobe-ache-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let socket = dir.join("ache-game.sock");
        let listener = UnixListener::bind(&socket).expect("bind fake ache");
        let lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let reader = BufReader::new(stream);
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    if let Ok(mut sink) = sink.lock() {
                        sink.push(line);
                    }
                }
            }
        });
        FakeAche { dir, lines }
    }

    fn socket(&self) -> PathBuf {
        self.dir.join("ache-game.sock")
    }

    fn lines(&self) -> Vec<String> {
        self.lines.lock().expect("lines").clone()
    }

    fn wait_for_lines(&self, count: usize) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let lines = self.lines();
            if lines.len() >= count {
                return lines;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {count} lines, got {}: {lines:?}",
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

fn fixed_clock(value: u64) -> Arc<dyn Fn() -> u64 + Send + Sync> {
    Arc::new(move || value)
}

fn output(fake: &FakeAche, clock: Arc<dyn Fn() -> u64 + Send + Sync>) -> AcheToyOutput {
    let out = AcheToyOutput::with_clock(
        AcheConfig {
            socket_path: fake.socket(),
            source_id: "strobe".to_string(),
        },
        clock,
    );
    out.connect();
    out.set_enabled(true);
    out
}

#[test]
fn a_known_pattern_emits_exact_wire_bytes() {
    let fake = FakeAche::start("exact");
    let mut out = output(&fake, fixed_clock(1_000));
    out.send_pattern(&[0.25, 0.5], 125);
    let lines = fake.wait_for_lines(2);
    assert_eq!(
        lines,
        vec![
            "{\"spec\":\"ache.game/v1\",\"source\":\"strobe\",\"kind\":\"set\",\"name\":\"scene.intensity\",\"value\":0.25,\"t_ms\":1000}",
            "{\"spec\":\"ache.game/v1\",\"source\":\"strobe\",\"kind\":\"set\",\"name\":\"scene.intensity\",\"value\":0.5,\"t_ms\":1001}",
        ]
    );
    let snapshot = out.snapshot();
    assert!(snapshot.connected);
    assert!(snapshot.streaming);
    assert_eq!(2, snapshot.events_sent);
    assert_eq!(None, snapshot.last_error);
    out.stop_all();
}

#[test]
fn twin_runs_are_byte_identical_under_a_tick_derived_clock() {
    let run = |tag: &str| -> Vec<String> {
        let fake = FakeAche::start(tag);
        let tick = Arc::new(AtomicU64::new(7));
        let clock_tick = Arc::clone(&tick);
        let clock: Arc<dyn Fn() -> u64 + Send + Sync> =
            Arc::new(move || clock_tick.fetch_add(3, Ordering::SeqCst));
        let out = output(&fake, clock);
        out.send_pattern(&[0.1, 0.2, 0.3, 0.4], 125);
        out.send_pattern(&[0.5, 0.6], 125);
        fake.wait_for_lines(6)
    };
    assert_eq!(run("twin-a"), run("twin-b"));
}

#[test]
fn stop_jumps_queued_levels_and_closes_the_mirror() {
    let fake = FakeAche::start("stop");
    let mut out = output(&fake, fixed_clock(5_000));
    // Flood the queue, then stop: the zero overtakes every level
    // still queued, and nothing level-shaped follows it.
    for _ in 0..40 {
        out.send_pattern(&[0.5; 8], 125);
    }
    out.stop_all();
    // Mirror closed: further level sends drop locally.
    out.send_pattern(&[0.9; 8], 125);
    let deadline = Instant::now() + Duration::from_secs(5);
    let lines = loop {
        let lines = fake.lines();
        if lines
            .last()
            .is_some_and(|line| line.contains("\"value\":0.0"))
        {
            break lines;
        }
        assert!(
            Instant::now() < deadline,
            "the zero never landed: {lines:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(
        lines.last().expect("lines").contains("\"value\":0.0"),
        "the zero is the last line out: {lines:?}"
    );
    // Give any wrongly-queued level a chance to appear; none may.
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(lines.len(), fake.lines().len());
    assert!(!out.snapshot().streaming);
}

#[test]
fn mirror_closed_sends_are_dropped_until_reenabled() {
    let fake = FakeAche::start("mirror");
    let mut out = output(&fake, fixed_clock(2_000));
    out.send_pattern(&[0.5], 125);
    fake.wait_for_lines(1);
    out.stop_all();
    let after_stop = fake.wait_for_lines(2);
    assert!(after_stop[1].contains("\"value\":0.0"));
    out.send_pattern(&[0.75], 125);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(2, fake.lines().len(), "dropped while the mirror is closed");
    out.set_enabled(true);
    out.send_pattern(&[0.75], 125);
    let lines = fake.wait_for_lines(3);
    assert!(lines[2].contains("\"value\":0.75"));
    out.stop_all();
}

#[test]
fn t_ms_is_strictly_increasing_under_a_stalled_clock() {
    let fake = FakeAche::start("stalled");
    let mut out = output(&fake, fixed_clock(42));
    out.send_pattern(&[0.1, 0.2, 0.3], 125);
    let lines = fake.wait_for_lines(3);
    let stamps: Vec<u64> = lines
        .iter()
        .map(|line| {
            let parsed: serde_json::Value = serde_json::from_str(line).expect("json line");
            parsed["t_ms"].as_u64().expect("t_ms")
        })
        .collect();
    assert_eq!(vec![42, 43, 44], stamps);
    out.stop_all();
}

#[test]
fn values_pass_through_unclamped() {
    let fake = FakeAche::start("unclamped");
    let mut out = output(&fake, fixed_clock(9_000));
    // 1.0 in -> 1.0 out: nothing in Strobe softens the value;
    // refusal above an operator ceiling is ache's job.
    out.send_pattern(&[1.0], 125);
    let lines = fake.wait_for_lines(1);
    assert!(lines[0].contains("\"value\":1.0"), "line: {}", lines[0]);
    out.stop_all();
}
