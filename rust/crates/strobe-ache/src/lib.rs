//! strobe-ache — Strobe's link to ache over `ache.game/v1` (G1).
//!
//! The game streams normalized scene values; ache owns everything
//! downstream: the operator's arming (`lovense_arm` — the game can
//! never arm ache), the player ceiling (the operator config's
//! `max_strength` / `ceiling_percent` — an over-ceiling event is
//! refused by ache with a typed `over_ceiling` refusal, never
//! clamped), held-channel decay after 500 ms of silence, and all
//! device transport. This crate is only a client: a worker thread
//! owning a lazily-connected Unix stream, fed by a channel, so the
//! fixed-step simulation is never blocked by IO.
//!
//! Wire format (one JSON object per line on a Unix socket):
//! `{"spec":"ache.game/v1","source","kind","name","value","t_ms"}`
//! with `value` in 0..=1 nominally (values pass through unclamped
//! from Strobe's side; ache validates) and `t_ms` strictly
//! increasing per source. Strobe emits only `set` events for the
//! single event name [`EVENT_NAME`].
//!
//! Platform note: the transport is a Unix socket, so the
//! link exists only on unix; elsewhere the worker runs with
//! no transport and reports the link unavailable, exactly as
//! it does on a unix host with no daemon listening.
//!
//! Stop discipline mirrors the retired bridge worker: a stop
//! (a zero `set` event) jumps queued level events in the worker's
//! drain, and a local mirror closes in the calling step — after
//! `stop_all`, level sends drop locally until `set_enabled(true)`.
//! A transport failure closes the mirror too (no resume on
//! reconnect) and is recorded in the published snapshot.

#![forbid(unsafe_code)]

#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde::Serialize;
use strobe_core::ToyOutput;

/// The wire spec identifier every event carries.
pub const SPEC: &str = "ache.game/v1";
/// The one event name Strobe streams.
pub const EVENT_NAME: &str = "scene.intensity";
/// The default ache game socket path. Must match the `socket`
/// in the operator's ache config (see `strobe-operator.toml`).
pub const DEFAULT_SOCKET_PATH: &str = "/run/user/1000/ache-game.sock";
/// The default source id. Must match a `[[game.source]]` id in
/// the operator's ache config.
pub const DEFAULT_SOURCE_ID: &str = "strobe";

/// Configuration for the ache link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcheConfig {
    /// Path of ache's `ache.game/v1` Unix socket.
    pub socket_path: PathBuf,
    /// The source id ache registered for this game.
    pub source_id: String,
}

impl Default for AcheConfig {
    fn default() -> Self {
        AcheConfig {
            socket_path: PathBuf::from(DEFAULT_SOCKET_PATH),
            source_id: DEFAULT_SOURCE_ID.to_string(),
        }
    }
}

/// A point-in-time view of the ache link, published by the worker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AcheSnapshot {
    /// True while the worker holds a live stream to ache.
    pub connected: bool,
    /// True while the local mirror passes level sends (streaming
    /// enabled game-side; ache's own arm is its operator's and is
    /// not visible here).
    pub streaming: bool,
    /// Total event lines written to ache since boot.
    pub events_sent: u64,
    /// The most recent transport failure, if any.
    pub last_error: Option<String>,
}

/// One `ache.game/v1` event, serialized in wire field order.
#[derive(Serialize)]
struct GameEvent<'a> {
    spec: &'a str,
    source: &'a str,
    kind: &'a str,
    name: &'a str,
    value: f64,
    t_ms: u64,
}

enum WorkerMessage {
    /// A level event line, tagged with the mirror epoch it was
    /// queued under; a stop bumps the epoch, so level lines queued
    /// before a stop are dropped by the worker even if the stop
    /// overtook them in an earlier batch.
    Level {
        line: String,
        epoch: u64,
    },
    /// The priority zero: jumps queued level events.
    Stop {
        line: String,
    },
    Connect,
    Disconnect,
    Shutdown,
}

fn is_stop_priority(message: &WorkerMessage) -> bool {
    matches!(message, WorkerMessage::Stop { .. })
}

struct Shared {
    cell: Mutex<AcheSnapshot>,
    mirror_open: AtomicBool,
    epoch: AtomicU64,
}

impl Shared {
    fn publish(&self, connected: bool, events_sent: u64, last_error: Option<String>) {
        if let Ok(mut cell) = self.cell.lock() {
            cell.connected = connected;
            cell.streaming = self.mirror_open.load(Ordering::SeqCst);
            cell.events_sent = events_sent;
            cell.last_error = last_error;
        }
    }
}

#[cfg(unix)]
fn run_worker(receiver: Receiver<WorkerMessage>, socket_path: PathBuf, shared: Arc<Shared>) {
    let mut stream: Option<UnixStream> = None;
    let mut events_sent: u64 = 0;
    let mut last_error: Option<String> = None;
    let mut connected = false;
    'outer: while let Ok(first) = receiver.recv() {
        // Drain everything already queued and let stops jump the
        // queue (stable: relative order otherwise preserved).
        let mut batch = vec![first];
        while let Ok(extra) = receiver.try_recv() {
            batch.push(extra);
        }
        batch.sort_by_key(|message| !is_stop_priority(message));
        for message in batch {
            match message {
                WorkerMessage::Shutdown => break 'outer,
                WorkerMessage::Connect => {
                    if stream.is_none() {
                        match UnixStream::connect(&socket_path) {
                            Ok(opened) => {
                                stream = Some(opened);
                                connected = true;
                            }
                            Err(error) => {
                                connected = false;
                                last_error = Some(error.to_string());
                                shared.mirror_open.store(false, Ordering::SeqCst);
                            }
                        }
                    }
                }
                WorkerMessage::Disconnect => {
                    stream = None;
                    connected = false;
                }
                WorkerMessage::Level { line, epoch } => {
                    if epoch != shared.epoch.load(Ordering::SeqCst) {
                        continue; // queued before a stop: dead.
                    }
                    if !shared.mirror_open.load(Ordering::SeqCst) {
                        continue; // mirror closed since queueing.
                    }
                    if !send_line(
                        &mut stream,
                        &socket_path,
                        &line,
                        &mut connected,
                        &mut events_sent,
                        &mut last_error,
                    ) {
                        shared.mirror_open.store(false, Ordering::SeqCst);
                    }
                }
                WorkerMessage::Stop { line } => {
                    // The zero goes out even with the mirror closed:
                    // it is the closing act itself.
                    let _ = send_line(
                        &mut stream,
                        &socket_path,
                        &line,
                        &mut connected,
                        &mut events_sent,
                        &mut last_error,
                    );
                }
            }
        }
        shared.publish(connected, events_sent, last_error.clone());
    }
}

/// The error the link reports where there is no transport.
#[cfg(not(unix))]
const PLATFORM_ERROR: &str =
    "ache link unavailable: unix sockets are not supported on this platform";

/// The worker on platforms without Unix sockets: ache's game
/// socket is a Unix socket, so there is no transport to reach
/// — every connect and send fails the way it does on a unix
/// host with no daemon listening (the error is published, the
/// mirror closes, level sends drop). The drain discipline —
/// batching, stop priority, epoch and mirror checks — is the
/// unix worker's own.
#[cfg(not(unix))]
fn run_worker(receiver: Receiver<WorkerMessage>, _socket_path: PathBuf, shared: Arc<Shared>) {
    let mut last_error: Option<String> = None;
    'outer: while let Ok(first) = receiver.recv() {
        let mut batch = vec![first];
        while let Ok(extra) = receiver.try_recv() {
            batch.push(extra);
        }
        batch.sort_by_key(|message| !is_stop_priority(message));
        for message in batch {
            match message {
                WorkerMessage::Shutdown => break 'outer,
                WorkerMessage::Connect => {
                    last_error = Some(PLATFORM_ERROR.to_string());
                    shared.mirror_open.store(false, Ordering::SeqCst);
                }
                WorkerMessage::Disconnect => {}
                WorkerMessage::Level { epoch, .. } => {
                    if epoch != shared.epoch.load(Ordering::SeqCst) {
                        continue; // queued before a stop: dead.
                    }
                    if !shared.mirror_open.load(Ordering::SeqCst) {
                        continue; // mirror closed since queueing.
                    }
                    last_error = Some(PLATFORM_ERROR.to_string());
                    shared.mirror_open.store(false, Ordering::SeqCst);
                }
                WorkerMessage::Stop { .. } => {
                    last_error = Some(PLATFORM_ERROR.to_string());
                }
            }
        }
        shared.publish(false, 0, last_error.clone());
    }
}

/// Ensure a stream, then write one line. On any failure the
/// stream is dropped (reconnect is lazy, on a later send) and
/// `false` is returned so the caller closes the mirror.
#[cfg(unix)]
fn send_line(
    stream: &mut Option<UnixStream>,
    socket_path: &PathBuf,
    line: &str,
    connected: &mut bool,
    events_sent: &mut u64,
    last_error: &mut Option<String>,
) -> bool {
    if stream.is_none() {
        match UnixStream::connect(socket_path) {
            Ok(opened) => {
                *stream = Some(opened);
                *connected = true;
            }
            Err(error) => {
                *connected = false;
                *last_error = Some(error.to_string());
                return false;
            }
        }
    }
    let writer = stream.as_mut().expect("stream checked above");
    match writer
        .write_all(line.as_bytes())
        .and_then(|()| writer.flush())
    {
        Ok(()) => {
            *events_sent += 1;
            true
        }
        Err(error) => {
            *stream = None;
            *connected = false;
            *last_error = Some(error.to_string());
            false
        }
    }
}

/// The `ToyOutput` adapter the session driver holds: Strobe's
/// synchronous seam over the async ache link.
///
/// `stop_all()` discharges in two parts: it closes the local
/// mirror *in the calling step* (a later level send cannot pass
/// until `set_enabled(true)`), and it queues a zero `set` event
/// the worker prioritizes ahead of queued output.
pub struct AcheToyOutput {
    config: AcheConfig,
    sender: Sender<WorkerMessage>,
    shared: Arc<Shared>,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    last_t_ms: Mutex<u64>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl AcheToyOutput {
    /// Build an adapter with the production wall-clock (millis
    /// since the Unix epoch).
    #[must_use]
    pub fn new(config: AcheConfig) -> AcheToyOutput {
        Self::with_clock(
            config,
            Arc::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_millis() as u64)
                    .unwrap_or(0)
            }),
        )
    }

    /// Build an adapter with an injected clock (tests and the
    /// deterministic fixture generator): the clock yields `t_ms`
    /// candidates; the adapter enforces strictly increasing
    /// timestamps per source regardless of the clock's behavior.
    #[must_use]
    pub fn with_clock(
        config: AcheConfig,
        clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> AcheToyOutput {
        let (sender, receiver) = channel::<WorkerMessage>();
        let shared = Arc::new(Shared {
            cell: Mutex::new(AcheSnapshot::default()),
            mirror_open: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
        });
        let worker_shared = Arc::clone(&shared);
        let socket_path = config.socket_path.clone();
        let join = std::thread::spawn(move || run_worker(receiver, socket_path, worker_shared));
        AcheToyOutput {
            config,
            sender,
            shared,
            clock,
            last_t_ms: Mutex::new(0),
            join: Mutex::new(Some(join)),
        }
    }

    /// The config this adapter was built with.
    #[must_use]
    pub fn config(&self) -> &AcheConfig {
        &self.config
    }

    /// The latest published snapshot.
    #[must_use]
    pub fn snapshot(&self) -> AcheSnapshot {
        let mut snapshot = self
            .shared
            .cell
            .lock()
            .map(|cell| cell.clone())
            .unwrap_or_default();
        snapshot.streaming = self.shared.mirror_open.load(Ordering::SeqCst);
        snapshot
    }

    /// True while the local mirror passes level sends.
    #[must_use]
    pub fn mirror_open(&self) -> bool {
        self.shared.mirror_open.load(Ordering::SeqCst)
    }

    /// Open the link to ache (lazy: the worker connects; failures
    /// land in the snapshot, never in the caller).
    pub fn connect(&self) {
        let _ = self.sender.send(WorkerMessage::Connect);
    }

    /// Close the link and the mirror.
    pub fn disconnect(&self) {
        self.shared.mirror_open.store(false, Ordering::SeqCst);
        let _ = self.sender.send(WorkerMessage::Disconnect);
    }

    /// Enable or disable streaming (game-side only — ache's arm
    /// is its operator's `lovense_arm`, which the game can never
    /// perform). Enabling re-opens the local mirror after a stop;
    /// disabling closes it without emitting a zero (use
    /// `stop_all` for the zeroing disable).
    pub fn set_enabled(&self, enabled: bool) {
        self.shared.mirror_open.store(enabled, Ordering::SeqCst);
        // Keep the published snapshot's streaming flag current.
        let connected = self.snapshot().connected;
        let events = self.snapshot().events_sent;
        let error = self.snapshot().last_error;
        self.shared.publish(connected, events, error);
    }

    /// Re-open the local mirror for a new action (the driver calls
    /// this when a session action legitimately resumes output
    /// after a stop).
    pub fn reopen(&self) {
        self.set_enabled(true);
    }

    /// Queue a pattern burst: one `set` event per sample for
    /// [`EVENT_NAME`]. `step_ms` is the chart's sampling stride;
    /// ache's `set` kind is set-and-hold, so the stride is not
    /// carried on the wire. Values pass through unclamped.
    /// Sends drop locally while the mirror is closed.
    pub fn send_pattern(&self, values: &[f64], _step_ms: u32) {
        if !self.mirror_open() {
            return;
        }
        let epoch = self.shared.epoch.load(Ordering::SeqCst);
        for value in values {
            let line = self.event_line(*value);
            let _ = self.sender.send(WorkerMessage::Level { line, epoch });
        }
    }

    fn next_t_ms(&self) -> u64 {
        let candidate = (self.clock)();
        let mut last = self.last_t_ms.lock().unwrap_or_else(|p| p.into_inner());
        *last = if candidate > *last {
            candidate
        } else {
            *last + 1
        };
        *last
    }

    fn event_line(&self, value: f64) -> String {
        let event = GameEvent {
            spec: SPEC,
            source: &self.config.source_id,
            kind: "set",
            name: EVENT_NAME,
            value,
            t_ms: self.next_t_ms(),
        };
        let mut line = serde_json::to_string(&event).expect("event serialization cannot fail");
        line.push('\n');
        line
    }
}

impl ToyOutput for AcheToyOutput {
    fn send(&mut self, value: f64) {
        self.send_pattern(&[value], 0);
    }

    fn stop_all(&mut self) {
        // Part 1: close the local mirror in this step, and bump
        // the epoch so level lines already queued are dead.
        self.shared.mirror_open.store(false, Ordering::SeqCst);
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        // Part 2: the zeroing event queues with stop priority.
        let line = self.event_line(0.0);
        let _ = self.sender.send(WorkerMessage::Stop { line });
    }
}

impl Drop for AcheToyOutput {
    fn drop(&mut self) {
        let _ = self.sender.send(WorkerMessage::Shutdown);
        if let Ok(mut join) = self.join.lock()
            && let Some(join) = join.take()
        {
            let _ = join.join();
        }
    }
}
