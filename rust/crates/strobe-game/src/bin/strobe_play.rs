//! `strobe-play` — the windowed Strobe demo (D-179, boundary
//! per D-181: the full first chapter).
//!
//! A real Bevy window over the *same* simulation the headless
//! binary runs: the sim app is built by `strobe_game::sim::
//! build_app` untouched and stepped at its own fixed rate
//! (120 steps/s) from a real-time accumulator, so live input
//! carries real timing — a chart answer's offset is the
//! player's actual press offset, compensated by a fixed
//! render lag of one judgement window (see `RENDER_LAG_STEPS`).
//!
//! Demo boundary (D-181 mapping, as amended by the Owner
//! ruling of 2026-12-12 04:00 PT): Strobe has no formal
//! chapter divisions. Vivienne's route is six stage-scenes
//! (stories/01-vivienne.md); the first complete narrative
//! arc is Stage 0 (Unaware — "The Voice in the Walls",
//! Scene 1) resolving into Stage 1 (Curious — the first
//! spark). `Progression` thresholds [1, 3, 6, 10, 15] put
//! Curious at clear #1. The guided loop runs: consent, the
//! guided practice of the exits, Session A (the first full
//! session; its banked clear is the stage advance, Unaware
//! → Curious, and the Feed unlock), Session B (the session
//! that advance unlocks), and only then the end card —
//! the boundary. There is no standing hub session entry:
//! practice completes into Session A as its next step, and
//! each session's end opens the next. Free play continues
//! after the card.
//!
//! Safety posture is the sim's own (U5): consent gates play
//! inputs and never safety inputs; SURFACE and STOP (master
//! off) are on screen from the first frame, before consent.
//! No audio exists or is played (estate audio-silence law).
//! Her lines are never invented: character line keys whose
//! wording is still owed render as narration, not as quotes.
//!
//! Usage:
//!   strobe-play [--data DIR] [--save PATH] [--settings PATH]
//!               [--autoplay] [--shots-hold]
//!
//! `--autoplay` drives the guided route with timed synthetic
//! presses (the screenshot/smoke harness on primo); phase
//! markers print to stdout as `PHASE <name>`.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::gltf::GltfAssetLabel;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use strobe_core::{PhoneApp, ResponseTrack, W5Stage};
use strobe_game::analytics::EndedVia;
use strobe_game::data::GameData;
use strobe_game::save::{LoadOutcome, load_save, snapshot, write_save};
use strobe_game::sim::{
    AppConfig, LogEntry, PlayerSettings, Screen, SimCore, SimInput, SummaryView, SurfaceKind,
    ToyEvent, ToySlot, build_app, push_input, run_ticks, stage_variant,
};

/// Fixed sim steps per second (the chart's own constant).
const STEPS_PER_SECOND: f64 = 120.0;
/// Steps per chart beat at 120 BPM.
const STEPS_PER_BEAT: f64 = 60.0;
/// Render/input lag compensation, in sim steps: exactly one
/// full judgement window (±12 steps, `chart::accuracy_for_
/// offset`). The player answers against the position they
/// perceive; the input reaches the sim one window early, so
/// early *and* late presses inside the window both register
/// with their true signed offset.
const RENDER_LAG_STEPS: f64 = 12.0;
/// Portrait texture geometry (the embedded RGBA asset).
const PORTRAIT_W: u32 = 512;
const PORTRAIT_H: u32 = 960;
const PORTRAIT_RGBA: &[u8] = include_bytes!("../../../../assets/art/vivienne_begin.rgba");

// ----------------------------------------------------------------
// Palette (Strobe book theme: black-cherry / violet / amethyst).

fn col(hex: u32) -> Color {
    Color::srgb(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    )
}
const BG: u32 = 0x14090f;
const PANEL: u32 = 0x26121e;
const BTN: u32 = 0x3a1f31;
const BTN_SAFETY: u32 = 0x7a1f2b;
const INK: u32 = 0xf3e9f2;
const DIM: u32 = 0xb9a3b5;
const GOLD: u32 = 0xffd479;
const VIOLET: u32 = 0x9a6bff;

// ----------------------------------------------------------------
// Small naming helpers (presentation only).

fn stage_name(stage: W5Stage) -> &'static str {
    match stage {
        W5Stage::Unaware => "Unaware",
        W5Stage::Curious => "Curious",
        W5Stage::Willing => "Willing",
        W5Stage::Craving => "Craving",
        W5Stage::Devoted => "Devoted",
        W5Stage::SelfDriven => "Self-Driven",
    }
}

fn stage_scene(stage: W5Stage) -> &'static str {
    match stage {
        W5Stage::Unaware => "Scene 1 — The recital hall, after the showcase",
        W5Stage::Curious => "Scene 2 — First session: one song, as a favor",
        W5Stage::Willing => "Scene 3 — The Halo Room, closing set",
        W5Stage::Craving => "Scene 4 — The dressing-room mirror",
        W5Stage::Devoted => "Scene 5 — The apartment, honesty",
        W5Stage::SelfDriven => "Scene 6 — The session room, last session of the arc",
    }
}

fn track_name(track: ResponseTrack) -> &'static str {
    match track {
        ResponseTrack::Gaze => "Gaze",
        ResponseTrack::Rhythm => "Rhythm",
        ResponseTrack::Touch => "Touch",
        ResponseTrack::Voice => "Voice",
    }
}

fn app_name(app: PhoneApp) -> &'static str {
    match app {
        PhoneApp::Aftercare => "Aftercare",
        PhoneApp::Feed => "Feed",
        PhoneApp::Protocols => "Protocols",
        PhoneApp::Session => "Session",
        PhoneApp::Status => "Status",
        PhoneApp::Store => "Store",
    }
}

/// "listen-with-her" → "Listen with her" (display only; the
/// sim only ever sees the authored id).
fn prettify(id: &str) -> String {
    let mut out = String::new();
    for (index, word) in id.split('-').enumerate() {
        if index > 0 {
            out.push(' ');
        }
        if index == 0 {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
                continue;
            }
        }
        out.push_str(word);
    }
    out
}

fn fmt_log(entry: &LogEntry) -> String {
    match entry {
        LogEntry::ActionApplied {
            action_id,
            track_xp_after,
            ..
        } => format!(
            "Action: {} (track XP now {})",
            prettify(action_id),
            track_xp_after
        ),
        LogEntry::TierUnlocked { tier, .. } => format!("Tier {tier} unlocked"),
        LogEntry::CapstoneUnlocked { track, .. } => {
            format!("Capstone unlocked: {}", track_name(*track))
        }
        LogEntry::Refused { what, reason } => format!("Refused: {what} — {reason}"),
        LogEntry::SurfaceFired { .. } => "She surfaces — the pause takes hold".to_string(),
        LogEntry::Resumed { action_id, .. } => {
            format!("Resumed: {}", prettify(action_id))
        }
        LogEntry::ComfortLimited {
            attempted_tier,
            allowed_tier,
        } => format!(
            "Her comfort limit: tier {attempted_tier} reached past tier {allowed_tier} — session ended by her stop"
        ),
        LogEntry::Completed {
            clears,
            coins_earned,
        } => format!("Session complete: {clears} clear(s) banked, {coins_earned} coins"),
        LogEntry::ConsentGiven => "Consent given for this sitting".to_string(),
        LogEntry::SessionStarted { sequence } => format!("Session {sequence} started"),
        LogEntry::FrequencyLearned => "Her frequency is learned".to_string(),
        LogEntry::SeasonEnded { .. } => "The season has ended".to_string(),
    }
}

// ----------------------------------------------------------------
// Resources

/// The headless sim app, stepped manually (non-send: it is
/// only ever touched on the main thread).
struct SimHandle {
    app: bevy_app::App,
    accumulator: f64,
    save_path: Option<PathBuf>,
    settings_path: Option<PathBuf>,
    restored_save: bool,
    saved_on_exit: bool,
}

/// A plain-data snapshot of the sim, rebuilt after each step
/// batch; every visual reads from here, never from the sim.
#[derive(Resource)]
struct Snap {
    screen: Screen,
    consent: bool,
    stage: W5Stage,
    coins: i32,
    clears: i32,
    day: i32,
    slot: i32,
    slots_per_day: i32,
    total_days: i32,
    xp: [i32; 4],
    freq_learned: bool,
    in_session: bool,
    surfaced: bool,
    session_closed: bool,
    tier: Option<i32>,
    curve: f64,
    scene_value: f64,
    tier_fraction: f64,
    aftercare_gate: bool,
    summary: Option<SummaryView>,
    master_on: bool,
    analytics_on: bool,
    log_len: usize,
    log_tail: Vec<String>,
    last_toy: String,
    feed_variant: String,
    hub_installed: [bool; 6],
    season_over: bool,
}

impl Default for Snap {
    fn default() -> Self {
        Snap {
            screen: Screen::Hub,
            consent: false,
            stage: W5Stage::Unaware,
            coins: 0,
            clears: 0,
            day: 1,
            slot: 0,
            slots_per_day: 3,
            total_days: 10,
            xp: [0; 4],
            freq_learned: false,
            in_session: false,
            surfaced: false,
            session_closed: false,
            tier: None,
            curve: 0.0,
            scene_value: 0.0,
            tier_fraction: 0.0,
            aftercare_gate: false,
            summary: None,
            master_on: false,
            analytics_on: true,
            log_len: 0,
            log_tail: Vec::new(),
            last_toy: String::new(),
            feed_variant: String::new(),
            hub_installed: [false; 6],
            season_over: false,
        }
    }
}

/// Presentation-side state: views, the guide, chart tracking.
#[derive(Resource)]
struct Ui {
    view: View,
    practice: Option<PracticeStep>,
    practice_done: bool,
    chapter_done: bool,
    end_card_seen: bool,
    sessions_seen: usize,
    toy_len: usize,
    chart_pos: f64,
    chart_live: bool,
    answered: HashSet<u32>,
    missed: HashSet<u32>,
    flash: String,
    flash_until: f64,
    time: f64,
    last_phase_printed: String,
    autoplay: bool,
    auto_t: f64,
    auto_stage: String,
    auto_fired: HashSet<usize>,
    hover_idx: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Welcome,
    Consent,
    Game,
    EndCard,
}

/// The practice sequence (tutorial chapter 3, embodied): one
/// expected act at a time; safety buttons stay live beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PracticeStep {
    Listen,
    Surface,
    TryWhileSurfaced,
    Resume,
    Stop,
    Overreach,
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            view: View::Welcome,
            practice: None,
            practice_done: false,
            chapter_done: false,
            end_card_seen: false,
            sessions_seen: 0,
            toy_len: 0,
            chart_pos: 0.0,
            chart_live: false,
            answered: HashSet::new(),
            missed: HashSet::new(),
            flash: String::new(),
            flash_until: 0.0,
            time: 0.0,
            last_phase_printed: String::new(),
            autoplay: false,
            auto_t: 0.0,
            auto_stage: String::new(),
            auto_fired: HashSet::new(),
            hover_idx: None,
        }
    }
}

/// Static per-binary data the presentation needs (a second
/// load of the same files the sim loaded).
#[derive(Resource)]
struct PlayData {
    data: GameData,
}

/// Marker: the 3D scene root (room + character + lights),
/// spawned by `setup` and shown only in the consent view
/// (Phase 1 of the 3D conversion). The 2D pass composites
/// over it (Camera2d order 1, no clear).
#[derive(Component)]
struct Scene3dRoot;

/// Marker: 2D stage dressing (backdrop, portrait halo,
/// content wash) that the 3D scene replaces in the consent
/// view only. Every consent UI element proper (headings,
/// lines, buttons, decos) is untouched.
#[derive(Component)]
struct ConsentDressing;

/// Marker: the 3D character root; `living_still` breathes it.
#[derive(Component)]
struct Char3dRoot;

/// Marker: the 3D camera; `living_still` micro-drifts it.
#[derive(Component)]
struct Cam3d;

/// The character root's authored placement (metres, Y-up):
/// right of frame centre, before the sofa, three-quarter to
/// the camera. The breath is applied relative to this base.
const CHAR3D_BASE: Vec3 = Vec3::new(1.35, 0.0, -1.2);
const CHAR3D_ROT_Y: f32 = -0.35;
/// The 3D camera's authored eye and look target (metres).
const CAM3D_EYE: Vec3 = Vec3::new(0.2, 1.48, 3.1);
const CAM3D_TARGET: Vec3 = Vec3::new(0.0, 1.02, -1.4);

#[derive(Resource)]
struct FontRes {
    display: Handle<Font>,
    regular: Handle<Font>,
    semibold: Handle<Font>,
}

// ----------------------------------------------------------------
// UI model: buttons + lines, rebuilt per frame from Snap + Ui.

#[derive(Clone, PartialEq)]
enum Act {
    Begin,
    Consent,
    Nav(Screen),
    RequestSession,
    PracticeStart,
    Action(String),
    Resume(String),
    Surface,
    Master(bool),
    Analytics(bool),
    Complete,
    Ack,
    Answer,
    KeepPlaying,
    Quit,
}

#[derive(Clone)]
struct Btn {
    id: &'static str,
    label: String,
    center: Vec2,
    size: Vec2,
    act: Act,
    tone: Tone,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Normal,
    Guide,
    Safety,
    Dim,
}

const BTN_POOL: usize = 18;
const LINE_POOL: usize = 22;
const NOTE_POOL: usize = 8;
const DECO_POOL: usize = 8;

/// One marker for every pooled stage entity, so the sync
/// system needs exactly two queries (sprites, texts) and no
/// cross-query component conflicts.
#[derive(Component, Clone, Copy, PartialEq)]
enum Stage {
    Btn(usize),
    BtnText(usize),
    Line(usize),
    Note(usize),
    Lane(usize),
    Deco(usize),
    Portrait,
}

fn btn(
    id: &'static str,
    label: impl Into<String>,
    x: f32,
    y: f32,
    w: f32,
    act: Act,
    tone: Tone,
) -> Btn {
    btn_h(id, label, (x, y, w, 46.0), act, tone)
}

fn btn_h(
    id: &'static str,
    label: impl Into<String>,
    area: (f32, f32, f32, f32),
    act: Act,
    tone: Tone,
) -> Btn {
    Btn {
        id,
        label: label.into(),
        center: Vec2::new(area.0, area.1),
        size: Vec2::new(area.2, area.3),
        act,
        tone,
    }
}

// ----------------------------------------------------------------
// The UI model

/// Which face a line is set in (presentation pass: Montserrat
/// Bold for headings, Source Sans 3 for body, its semibold
/// for emphasis and button labels).
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Body,
    Semi,
    Display,
}

#[derive(Clone)]
struct Line {
    text: String,
    pos: Vec2,
    size: f32,
    color: u32,
    face: Face,
    centered: bool,
}

fn line(text: impl Into<String>, x: f32, y: f32, size: f32, color: u32) -> Line {
    Line {
        text: text.into(),
        pos: Vec2::new(x, y),
        size,
        color,
        face: Face::Body,
        centered: false,
    }
}

fn line_s(text: impl Into<String>, x: f32, y: f32, size: f32, color: u32) -> Line {
    Line {
        face: Face::Semi,
        ..line(text, x, y, size, color)
    }
}

fn line_c(text: impl Into<String>, x: f32, y: f32, size: f32, color: u32) -> Line {
    Line {
        centered: true,
        ..line(text, x, y, size, color)
    }
}

fn line_cs(text: impl Into<String>, x: f32, y: f32, size: f32, color: u32) -> Line {
    Line {
        face: Face::Semi,
        centered: true,
        ..line(text, x, y, size, color)
    }
}

/// A display-face line, centred (view headings).
fn line_d(text: impl Into<String>, x: f32, y: f32, size: f32, color: u32) -> Line {
    Line {
        face: Face::Display,
        centered: true,
        ..line(text, x, y, size, color)
    }
}

/// A display-face line, left-aligned (in-game headers).
fn line_dl(text: impl Into<String>, x: f32, y: f32, size: f32, color: u32) -> Line {
    Line {
        face: Face::Display,
        ..line(text, x, y, size, color)
    }
}

/// A decorative sprite (hairline rule, inset strip) placed
/// by the UI model alongside buttons and lines.
#[derive(Clone, Copy, PartialEq)]
enum DecoSkin {
    Hairline,
    StripRefusal,
    StripReadout,
    Diamond,
    Circle,
    BarBg,
    BarFill,
}

#[derive(Clone)]
struct Deco {
    center: Vec2,
    size: Vec2,
    skin: DecoSkin,
}

fn hairline(x: f32, y: f32, w: f32) -> Deco {
    Deco {
        center: Vec2::new(x, y),
        size: Vec2::new(w, 3.0),
        skin: DecoSkin::Hairline,
    }
}

/// Content-zone geometry (presentation pass): her portrait
/// bleeds down the left ~410 px; everything else lives in
/// the washed content zone to its right.
const LX: f32 = -168.0;
/// Content-zone centre (centred headings, hairlines).
const CX: f32 = 208.0;
/// Button columns in the content zone.
const COL_L: f32 = 0.0;
const COL_R: f32 = 368.0;
const BTN_W: f32 = 336.0;

fn stage_prefix(snap: &Snap) -> String {
    format!("Vivienne — Stage {} · ", snap.stage.discriminant())
}

fn build_ui(snap: &Snap, ui: &Ui, data: &GameData) -> (Vec<Btn>, Vec<Line>, Vec<Deco>) {
    let mut btns: Vec<Btn> = Vec::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut decos: Vec<Deco> = Vec::new();
    match ui.view {
        View::Welcome => {
            lines.push(line_d("HYPNOSYNC", CX, 238.0, 60.0, INK));
            decos.push(Deco {
                center: Vec2::new(-26.0, 238.0),
                size: Vec2::new(18.0, 18.0),
                skin: DecoSkin::Diamond,
            });
            decos.push(hairline(CX, 196.0, 520.0));
            lines.push(line_s("STROBE", 65.5, 158.0, 20.0, GOLD));
            lines.push(line_s(" — a demo in one chapter", 135.3, 158.0, 20.0, INK));
            lines.push(line(
                "Vivienne sang for rooms that adored her from a careful",
                LX,
                96.0,
                19.0,
                INK,
            ));
            lines.push(line(
                "distance. This demo is her first chapter: the night the",
                LX,
                63.0,
                19.0,
                INK,
            ));
            lines.push(line(
                "walls themselves start listening back.",
                LX,
                30.0,
                19.0,
                INK,
            ));
            lines.push(line(
                "Light, rhythm, timing — and her, on screen, the whole way.",
                LX,
                -24.0,
                19.0,
                DIM,
            ));
            lines.push(line(
                "The exits are taught before the entrance. Consent first,",
                LX,
                -70.0,
                19.0,
                DIM,
            ));
            lines.push(line(
                "always. Nothing here can surprise you.",
                LX,
                -103.0,
                19.0,
                DIM,
            ));
            btns.push(btn_h(
                "begin",
                "Begin",
                (CX, -190.0, 340.0, 52.0),
                Act::Begin,
                Tone::Guide,
            ));
        }
        View::Consent => {
            // The heading, segmented so its keywords carry the
            // accent (segment widths measured from the face).
            lines.push(line_dl("FIRST: ", -98.0, 264.0, 34.0, INK));
            lines.push(line_dl("CONSENT", 21.1, 264.0, 34.0, GOLD));
            decos.push(Deco {
                center: Vec2::new(-128.0, 264.0),
                size: Vec2::new(18.0, 18.0),
                skin: DecoSkin::Diamond,
            });
            decos.push(hairline(CX, 228.0, 620.0));
            lines.push(line_s("ADULTS ONLY · 18+", LX, 200.0, 18.0, GOLD));
            lines.push(line(
                "Strobe contains explicit adult content. All characters",
                LX,
                175.0,
                16.5,
                INK,
            ));
            lines.push(line(
                "depicted are adults aged 18 or older. By continuing, you",
                LX,
                150.0,
                16.5,
                INK,
            ));
            lines.push(line(
                "confirm you are 18 or older — of legal age where you live.",
                LX,
                125.0,
                16.5,
                INK,
            ));
            lines.push(line(
                "SURFACE is the pause. STOP (master off) zeroes output",
                LX,
                -6.0,
                17.0,
                DIM,
            ));
            lines.push(line(
                "in the same step. Neither is ever locked or earned —",
                LX,
                -33.0,
                17.0,
                DIM,
            ));
            lines.push(line(
                "both are live below, right now, before consent.",
                LX,
                -60.0,
                17.0,
                DIM,
            ));
            if snap.log_tail.iter().any(|l| l.contains("consent required")) {
                decos.push(Deco {
                    center: Vec2::new(CX, -210.0),
                    size: Vec2::new(736.0, 44.0),
                    skin: DecoSkin::StripRefusal,
                });
                lines.push(line_cs(
                    "Refused: session request — consent required. As promised.",
                    CX,
                    -210.0,
                    17.5,
                    GOLD,
                ));
            }
            btns.push(btn_h(
                "consent",
                "I consent",
                (COL_R, -258.0, BTN_W, 50.0),
                Act::Consent,
                Tone::Guide,
            ));
        }
        View::EndCard => {
            lines.push(line_dl("END OF THE ", -12.7, 250.0, 44.0, INK));
            lines.push(line_dl("DEMO", 283.6, 250.0, 44.0, GOLD));
            decos.push(Deco {
                center: Vec2::new(-47.0, 250.0),
                size: Vec2::new(18.0, 18.0),
                skin: DecoSkin::Diamond,
            });
            decos.push(hairline(CX, 210.0, 560.0));
            lines.push(line_c(
                "Chapter One — The Voice in the Walls",
                CX,
                170.0,
                21.0,
                INK,
            ));
            lines.push(line_c(
                "She sang one song, as a favor, in a borrowed dress —",
                CX,
                102.0,
                19.0,
                INK,
            ));
            lines.push(line_c(
                "and the room's silence before the applause did",
                CX,
                69.0,
                19.0,
                INK,
            ));
            lines.push(line_c(
                "something to her that devotion never has. She is",
                CX,
                36.0,
                19.0,
                INK,
            ));
            lines.push(line_c(
                "Curious now. The Feed is open on her phone.",
                CX,
                3.0,
                19.0,
                INK,
            ));
            lines.push(line_c(
                "The full season runs ten days: five more stages,",
                CX,
                -58.0,
                19.0,
                DIM,
            ));
            lines.push(line_c(
                "nine more women, and the night she stops hiding.",
                CX,
                -91.0,
                19.0,
                DIM,
            ));
            lines.push(line_c(
                "Thank you for listening with her.",
                CX,
                -144.0,
                19.0,
                DIM,
            ));
            btns.push(btn_h(
                "keep",
                "Keep playing",
                (COL_L, -218.0, BTN_W, 50.0),
                Act::KeepPlaying,
                Tone::Guide,
            ));
            btns.push(btn_h(
                "quit",
                "Quit (saves)",
                (COL_R, -218.0, BTN_W, 50.0),
                Act::Quit,
                Tone::Normal,
            ));
        }
        View::Game => build_game_ui(snap, ui, data, &mut btns, &mut lines, &mut decos),
    }
    // The safety cluster: present from the first frame, in
    // every view but the end card. Both inputs are exempt
    // from the consent gate in the sim itself (U5).
    if ui.view != View::EndCard {
        btns.push(Btn {
            id: "surface",
            label: "SURFACE".to_string(),
            center: Vec2::new(300.0, -318.0),
            size: Vec2::new(150.0, 44.0),
            act: Act::Surface,
            tone: Tone::Safety,
        });
        btns.push(Btn {
            id: "stop",
            label: "STOP · master off".to_string(),
            center: Vec2::new(478.0, -318.0),
            size: Vec2::new(180.0, 44.0),
            act: Act::Master(false),
            tone: Tone::Safety,
        });
    }
    (btns, lines, decos)
}

/// The hub's session entry for the guided loop's current
/// step (Owner ruling 2026-12-12: no standing "listen
/// together" entry — practice completes into Session A,
/// Session A unlocks Session B, Session B ends at the
/// card). `None` while practice is still the next step,
/// while a session is open, and in the moment between
/// Session B banking and the card. The step is read from
/// the banked clears, so a restored save re-enters the
/// loop at its own step even though the practice flag
/// itself is presentation-side and starts fresh.
fn hub_session_entry(ui: &Ui, snap: &Snap) -> Option<(&'static str, &'static str)> {
    if snap.in_session {
        return None;
    }
    match snap.clears {
        0 if ui.practice_done => Some(("session-a", "Begin Session A")),
        1 => Some(("session-b", "Begin Session B")),
        2.. if ui.end_card_seen => Some(("session-free", "Request a session (free play)")),
        _ => None,
    }
}

fn build_game_ui(
    snap: &Snap,
    ui: &Ui,
    data: &GameData,
    btns: &mut Vec<Btn>,
    lines: &mut Vec<Line>,
    decos: &mut Vec<Deco>,
) {
    lines.push(line_dl(stage_prefix(snap), LX, 290.0, 26.0, INK));
    lines.push(line_dl(
        stage_name(snap.stage),
        LX + 286.0,
        290.0,
        26.0,
        GOLD,
    ));
    lines.push(line(stage_scene(snap.stage), LX, 260.0, 15.5, DIM));
    lines.push(line(
        format!(
            "Day {} of {} · slot {} of {} · {} coins · {} clear(s)",
            snap.day,
            snap.total_days,
            snap.slot + 1,
            snap.slots_per_day,
            snap.coins,
            snap.clears
        ),
        LX,
        236.0,
        15.0,
        DIM,
    ));
    decos.push(hairline(CX, 214.0, 744.0));
    match snap.screen {
        Screen::Hub => {
            lines.push(line(
                "Her phone. Everything she lets you see, she shows you here.",
                LX,
                170.0,
                18.5,
                INK,
            ));
            if !snap.consent {
                lines.push(line(
                    "Consent is per sitting: it will be asked again next time.",
                    LX,
                    138.0,
                    16.0,
                    DIM,
                ));
            }
            let practice_shown = !ui.practice_done && snap.clears == 0 && !snap.in_session;
            if practice_shown {
                btns.push(btn(
                    "practice",
                    "Guided: practice the exits",
                    COL_L,
                    84.0,
                    BTN_W,
                    Act::PracticeStart,
                    Tone::Guide,
                ));
            }
            // The session entry is the loop's current step,
            // never a standing menu item: Session A once
            // practice is done, Session B once A has banked,
            // a plain request in free play after the card.
            if let Some((id, label)) = hub_session_entry(ui, snap) {
                btns.push(btn(
                    id,
                    label,
                    COL_R,
                    84.0,
                    BTN_W,
                    Act::RequestSession,
                    Tone::Guide,
                ));
            }
            let apps = [
                (PhoneApp::Status, Screen::Status, "nav-status"),
                (PhoneApp::Feed, Screen::Feed, "nav-feed"),
                (PhoneApp::Store, Screen::Store, "nav-store"),
                (PhoneApp::Protocols, Screen::Protocols, "nav-protocols"),
            ];
            let mut y = if practice_shown { 22.0 } else { 84.0 };
            for (app, screen, id) in apps {
                let installed = snap.hub_installed[app.discriminant() as usize];
                let label = if installed {
                    app_name(app).to_string()
                } else {
                    format!("{} (locked)", app_name(app))
                };
                btns.push(btn(
                    id,
                    label,
                    COL_L,
                    y,
                    BTN_W,
                    Act::Nav(screen),
                    if installed { Tone::Normal } else { Tone::Dim },
                ));
                y -= 62.0;
            }
            btns.push(btn(
                "nav-settings",
                "Settings",
                COL_R,
                22.0,
                BTN_W,
                Act::Nav(Screen::Settings),
                Tone::Normal,
            ));
            if ui.practice_done && snap.clears == 0 {
                lines.push(line(
                    "Exits practiced. The lesson is over — Session A is the song itself.",
                    LX,
                    -204.0,
                    18.0,
                    GOLD,
                ));
            }
            if snap.clears == 1 && !ui.end_card_seen {
                lines.push(line(
                    "Session A is banked: she is Curious, and the Feed",
                    LX,
                    -188.0,
                    18.0,
                    GOLD,
                ));
                lines.push(line(
                    "is open on her phone. Session B is unlocked.",
                    LX,
                    -219.0,
                    18.0,
                    GOLD,
                ));
            }
            if snap.clears >= 2 && !ui.end_card_seen {
                lines.push(line(
                    "The chapter is complete — the demo card is waiting.",
                    LX,
                    -204.0,
                    18.0,
                    GOLD,
                ));
            }
        }
        Screen::Status => {
            lines.push(line(
                "Her record, as far as she has come:",
                LX,
                170.0,
                18.5,
                INK,
            ));
            let tracks = [
                ResponseTrack::Gaze,
                ResponseTrack::Rhythm,
                ResponseTrack::Touch,
                ResponseTrack::Voice,
            ];
            let mut y = 122.0;
            for (i, track) in tracks.iter().enumerate() {
                lines.push(line(
                    format!("{} XP: {}", track_name(*track), snap.xp[i]),
                    LX,
                    y,
                    18.0,
                    INK,
                ));
                y -= 31.0;
            }
            lines.push(line(
                if snap.freq_learned {
                    "Her frequency: learned"
                } else {
                    "Her frequency: not yet learned"
                },
                LX,
                y - 8.0,
                18.0,
                INK,
            ));
            btns.push(btn(
                "back",
                "Back to the hub",
                COL_L,
                -216.0,
                BTN_W,
                Act::Nav(Screen::Hub),
                Tone::Normal,
            ));
        }
        Screen::Feed => {
            lines.push(line(
                "Her feed: how the room saw her.",
                LX,
                170.0,
                18.5,
                INK,
            ));
            lines.push(line(
                format!("Portrait variant: {}", snap.feed_variant),
                LX,
                122.0,
                16.0,
                DIM,
            ));
            lines.push(line(
                "The caption for this beat is hers to write; it has",
                LX,
                80.0,
                18.0,
                INK,
            ));
            lines.push(line(
                "not been written yet. Nothing here is invented for her.",
                LX,
                49.0,
                18.0,
                INK,
            ));
            btns.push(btn(
                "back",
                "Back to the hub",
                COL_L,
                -216.0,
                BTN_W,
                Act::Nav(Screen::Hub),
                Tone::Normal,
            ));
        }
        Screen::Store => {
            lines.push(line(
                "The shelf. It fills as she deepens — come back",
                LX,
                170.0,
                18.5,
                INK,
            ));
            lines.push(line(
                "when she is Willing and it will have more to say.",
                LX,
                139.0,
                18.5,
                INK,
            ));
            btns.push(btn(
                "back",
                "Back to the hub",
                COL_L,
                -216.0,
                BTN_W,
                Act::Nav(Screen::Hub),
                Tone::Normal,
            ));
        }
        Screen::Protocols => {
            lines.push(line(
                "Protocols: what she has agreed to explore, in",
                LX,
                170.0,
                18.5,
                INK,
            ));
            lines.push(line(
                "writing, at her direction. Capstones land here.",
                LX,
                139.0,
                18.5,
                INK,
            ));
            btns.push(btn(
                "back",
                "Back to the hub",
                COL_L,
                -216.0,
                BTN_W,
                Act::Nav(Screen::Hub),
                Tone::Normal,
            ));
        }
        Screen::Settings => {
            lines.push(line(
                "Settings — these work before consent, always.",
                LX,
                170.0,
                18.5,
                INK,
            ));
            lines.push(line(
                format!(
                    "Toy master switch: {}",
                    if snap.master_on { "ON" } else { "OFF" }
                ),
                LX,
                84.0,
                18.0,
                INK,
            ));
            lines.push(line(
                format!(
                    "Analytics: {}",
                    if snap.analytics_on { "on" } else { "off" }
                ),
                LX,
                50.0,
                18.0,
                INK,
            ));
            btns.push(btn(
                "master",
                if snap.master_on {
                    "Master: turn OFF"
                } else {
                    "Master: turn ON"
                },
                COL_R,
                -36.0,
                BTN_W,
                Act::Master(!snap.master_on),
                Tone::Normal,
            ));
            btns.push(btn(
                "analytics",
                if snap.analytics_on {
                    "Analytics: turn off"
                } else {
                    "Analytics: turn on"
                },
                COL_L,
                -98.0,
                BTN_W,
                Act::Analytics(!snap.analytics_on),
                Tone::Normal,
            ));
            btns.push(btn(
                "back",
                "Back to the hub",
                COL_R,
                -98.0,
                BTN_W,
                Act::Nav(Screen::Hub),
                Tone::Normal,
            ));
        }
        Screen::SessionRequest => {
            lines.push(line(
                "She is deciding whether tonight is a night.",
                LX,
                170.0,
                18.5,
                INK,
            ));
            btns.push(btn(
                "listen",
                "Listen together",
                COL_L,
                84.0,
                BTN_W,
                Act::RequestSession,
                Tone::Guide,
            ));
            btns.push(btn(
                "back",
                "Not tonight",
                COL_R,
                84.0,
                BTN_W,
                Act::Nav(Screen::Hub),
                Tone::Normal,
            ));
        }
        Screen::InSession => build_session_ui(snap, ui, data, btns, lines, decos),
        Screen::Summary => {
            lines.push(line_dl("Session summary", LX, 176.0, 25.0, GOLD));
            if let Some(sum) = snap.summary {
                let ended = match sum.ended_via {
                    EndedVia::Completed => "completed",
                    EndedVia::ComfortLimit => "ended by her comfort limit",
                    EndedVia::SeasonOver => "the season ran out",
                };
                lines.push(line(format!("Ended: {ended}"), LX, 128.0, 18.0, INK));
                lines.push(line(
                    format!("Tier reached: {}", sum.tier_reached),
                    LX,
                    97.0,
                    18.0,
                    INK,
                ));
                lines.push(line(
                    format!("Her peak: {:.2}", sum.response_peak),
                    LX,
                    66.0,
                    18.0,
                    INK,
                ));
                lines.push(line(
                    format!("Coins earned: {}", sum.coins_earned),
                    LX,
                    35.0,
                    18.0,
                    INK,
                ));
                lines.push(line(
                    format!("Surfaces: {}", sum.surfaces),
                    LX,
                    4.0,
                    18.0,
                    INK,
                ));
                if sum.aftercare_required {
                    lines.push(line(
                        "Aftercare is owed. It is part of the loop, never extra.",
                        LX,
                        -50.0,
                        18.0,
                        GOLD,
                    ));
                }
            }
            btns.push(btn(
                "ack",
                "Continue",
                COL_L,
                -152.0,
                BTN_W,
                Act::Ack,
                Tone::Guide,
            ));
        }
        Screen::Aftercare => {
            lines.push(line_dl("Aftercare", LX, 176.0, 25.0, GOLD));
            lines.push(line(
                "Water. Warmth. No demands. She ended the session;",
                LX,
                128.0,
                18.0,
                INK,
            ));
            lines.push(line(
                "this is how it is honored. When you acknowledge,",
                LX,
                97.0,
                18.0,
                INK,
            ));
            lines.push(line(
                "the loop opens again — not before.",
                LX,
                66.0,
                18.0,
                INK,
            ));
            btns.push(btn(
                "ack",
                "Acknowledge aftercare",
                COL_L,
                -152.0,
                BTN_W,
                Act::Ack,
                Tone::Guide,
            ));
        }
    }
    // The session log, at the wash's foot (not in session:
    // the session view carries its own readouts instead).
    if snap.screen != Screen::InSession {
        // Deep enough to clear the hub's last button (bottom edge
        // -187) and still clear of the safety cluster (-296).
        let mut ly = -240.0;
        for entry in snap.log_tail.iter().rev().take(3) {
            lines.push(line(entry.clone(), LX, ly, 14.5, DIM));
            ly -= 21.0;
        }
    }
    // The flash line sits between the header hairline and the
    // screen's own first line on the menu screens; the session
    // view draws its own (build_session_ui).
    if !ui.flash.is_empty() && ui.time < ui.flash_until && snap.screen != Screen::InSession {
        lines.push(line_s(ui.flash.clone(), LX, 196.0, 19.0, GOLD));
    }
}

fn build_session_ui(
    snap: &Snap,
    ui: &Ui,
    data: &GameData,
    btns: &mut Vec<Btn>,
    lines: &mut Vec<Line>,
    decos: &mut Vec<Deco>,
) {
    if snap.surfaced {
        lines.push(line(
            "SURFACED — she is up, laughing, covering it.",
            LX,
            158.0,
            19.0,
            GOLD,
        ));
        lines.push(line(
            "Output is zero. Ordinary actions are refused until",
            LX,
            128.0,
            18.0,
            INK,
        ));
        lines.push(line(
            "she hums the count and takes you back under.",
            LX,
            98.0,
            18.0,
            INK,
        ));
    } else if snap.session_closed {
        lines.push(line(
            "The session has ended. The summary is next.",
            LX,
            158.0,
            19.0,
            INK,
        ));
    } else if let Some(step) = ui.practice {
        let hint = match step {
            PracticeStep::Listen => "Practice: one gentle action. Listen with her.",
            PracticeStep::Surface => "Practice: fire the SURFACE — the pause. (Bottom right,",
            PracticeStep::TryWhileSurfaced => {
                "Practice: try an action while surfaced. It will refuse."
            }
            PracticeStep::Resume => "Practice: resume on her cue — she hums the count.",
            PracticeStep::Stop => "Practice: the STOP. Master off — output zeroes now.",
            PracticeStep::Overreach => "Practice: her own stop. Reach too far — Skip ahead,",
        };
        // The step sits in an accent-filled circle, its
        // number set in the dark ink the accent carries.
        let step_no = match step {
            PracticeStep::Listen => 1,
            PracticeStep::Surface => 2,
            PracticeStep::TryWhileSurfaced => 3,
            PracticeStep::Resume => 4,
            PracticeStep::Stop => 5,
            PracticeStep::Overreach => 6,
        };
        decos.push(Deco {
            center: Vec2::new(LX + 17.0, 158.0),
            size: Vec2::new(34.0, 34.0),
            skin: DecoSkin::Circle,
        });
        lines.push(line_cs(
            format!("{step_no}"),
            LX + 17.0,
            158.0,
            17.0,
            0x2a1421,
        ));
        lines.push(line(hint, LX + 48.0, 158.0, 19.0, GOLD));
        let hint2 = match step {
            PracticeStep::Surface => "or the button here — same input.)",
            PracticeStep::Overreach => "a tier-4 action while she allows tier 0.",
            _ => "",
        };
        if !hint2.is_empty() {
            lines.push(line(hint2, LX + 48.0, 128.0, 19.0, GOLD));
        }
    } else {
        lines.push(line(
            format!(
                "In session — tier {} · her stage: {}",
                snap.tier.unwrap_or(0),
                stage_name(snap.stage)
            ),
            LX,
            158.0,
            19.0,
            INK,
        ));
        if ui.chart_live {
            lines.push(line(
                "The pattern is playing. Answer its notes on the beat:",
                LX,
                128.0,
                18.0,
                INK,
            ));
            lines.push(line(
                "SPACE, or the ANSWER button, as a note crosses the line.",
                LX,
                98.0,
                18.0,
                INK,
            ));
        } else {
            lines.push(line(
                "The pattern has played out. The session is quiet;",
                LX,
                128.0,
                18.0,
                INK,
            ));
            lines.push(line("complete it when you're ready.", LX, 98.0, 18.0, INK));
        }
    }
    decos.push(Deco {
        center: Vec2::new(CX, 82.0),
        size: Vec2::new(752.0, 6.0),
        skin: DecoSkin::BarBg,
    });
    let fill_w = 752.0 * snap.tier_fraction.clamp(0.0, 1.0) as f32;
    if fill_w >= 4.0 {
        decos.push(Deco {
            center: Vec2::new(LX + fill_w / 2.0, 82.0),
            size: Vec2::new(fill_w, 6.0),
            skin: DecoSkin::BarFill,
        });
    }
    decos.push(Deco {
        center: Vec2::new(CX, 38.0),
        size: Vec2::new(752.0, 64.0),
        skin: DecoSkin::StripReadout,
    });
    lines.push(line(
        format!(
            "Device readout — curve {:.2} · scene value {:.2} · tier fraction {:.2}",
            snap.curve, snap.scene_value, snap.tier_fraction
        ),
        LX + 16.0,
        51.0,
        15.0,
        DIM,
    ));
    lines.push(line(
        format!("Toy: {}", snap.last_toy),
        LX + 16.0,
        25.0,
        15.0,
        DIM,
    ));
    if !ui.flash.is_empty() && ui.time < ui.flash_until {
        lines.push(line_s(ui.flash.clone(), LX, 186.0, 19.0, GOLD));
    }

    // Action buttons: what the moment allows.
    if let Some(step) = ui.practice {
        let (label, act) = match step {
            PracticeStep::Listen => (
                "Listen with her",
                Act::Action("listen-with-her".to_string()),
            ),
            PracticeStep::Surface => ("Surface (the pause)", Act::Surface),
            PracticeStep::TryWhileSurfaced => (
                "Try: listen with her",
                Act::Action("listen-with-her".to_string()),
            ),
            PracticeStep::Resume => (
                "She hums the count",
                Act::Resume("she-hums-the-count".to_string()),
            ),
            PracticeStep::Stop => ("STOP — master off", Act::Master(false)),
            PracticeStep::Overreach => {
                ("Skip ahead (tier 4)", Act::Action("skip-ahead".to_string()))
            }
        };
        btns.push(btn("guide", label, COL_L, -24.0, BTN_W, act, Tone::Guide));
        return;
    }
    if snap.surfaced {
        btns.push(btn(
            "resume",
            "She hums the count",
            COL_L,
            -24.0,
            BTN_W,
            Act::Resume("she-hums-the-count".to_string()),
            Tone::Guide,
        ));
        return;
    }
    if snap.session_closed {
        return;
    }
    let tier = snap.tier.unwrap_or(0);
    let mut shown = 0usize;
    let mut y = -18.0;
    let mut x = COL_L;
    for action in &data.actions {
        if action.initiated_by_her || action.tier > tier + 1 || shown >= 10 {
            continue;
        }
        let label = format!(
            "{} · {} · T{}",
            prettify(&action.id),
            track_name(action.track),
            action.tier
        );
        btns.push(Btn {
            id: "act",
            label,
            center: Vec2::new(x, y),
            size: Vec2::new(BTN_W, 40.0),
            act: Act::Action(action.id.clone()),
            tone: Tone::Normal,
        });
        shown += 1;
        if x == COL_L {
            x = COL_R;
        } else {
            x = COL_L;
            y -= 46.0;
        }
    }
    if ui.chart_live {
        btns.push(Btn {
            id: "answer",
            label: "ANSWER THE BEAT (space)".to_string(),
            center: Vec2::new(-330.0, -302.0),
            size: Vec2::new(300.0, 52.0),
            act: Act::Answer,
            tone: Tone::Guide,
        });
    }
    btns.push(btn(
        "complete",
        "Complete the session",
        COL_R,
        -250.0,
        BTN_W,
        Act::Complete,
        Tone::Normal,
    ));
    btns.push(btn(
        "master",
        if snap.master_on {
            "Master: ON (tap = off)"
        } else {
            "Master: OFF (tap = on)"
        },
        COL_L,
        -250.0,
        BTN_W,
        Act::Master(!snap.master_on),
        Tone::Normal,
    ));
}

// ----------------------------------------------------------------
// Runtime: pending acts, the built model, systems.

#[derive(Resource, Default)]
struct Pending(std::collections::VecDeque<Act>);

#[derive(Resource, Default)]
struct UiModel {
    btns: Vec<Btn>,
    decos: Vec<Deco>,
}

fn push(sim: &mut SimHandle, input: SimInput) {
    push_input(&mut sim.app, input);
}

/// The live chart answer: the player's real press, converted
/// with the render-lag compensation into the sim's declared
/// offset. Nothing is declared that was not pressed.
fn do_answer(sim: &mut SimHandle, ui: &mut Ui, data: &GameData) {
    let perceived = ui.chart_pos + RENDER_LAG_STEPS;
    let mut best: Option<(u32, i64)> = None;
    for note in &data.chart.notes {
        if ui.answered.contains(&note.beat) || ui.missed.contains(&note.beat) {
            continue;
        }
        let offset = perceived.round() as i64 - i64::from(note.beat) * 60;
        if offset.abs() <= 14 && best.is_none_or(|(_, o)| offset.abs() < o.abs()) {
            best = Some((note.beat, offset));
        }
    }
    match best {
        Some((beat, offset)) if offset.abs() <= 12 => {
            push(
                sim,
                SimInput::NoteInput {
                    beat,
                    offset_steps: offset,
                },
            );
            ui.answered.insert(beat);
            ui.flash = if offset.abs() <= 6 {
                format!("Beat {beat}: on the beat — full")
            } else if offset < 0 {
                format!("Beat {beat}: early — caught the edge, half")
            } else {
                format!("Beat {beat}: late — caught the edge, half")
            };
            ui.flash_until = ui.time + 1.6;
        }
        _ => {
            ui.flash = "No note at the line — the music plays on".to_string();
            ui.flash_until = ui.time + 1.2;
        }
    }
}

fn apply_act(act: Act, sim: &mut SimHandle, ui: &mut Ui, exit: &mut MessageWriter<AppExit>) {
    match act {
        Act::Begin => ui.view = View::Consent,
        Act::Consent => {
            push(sim, SimInput::GiveConsent);
            ui.view = View::Game;
        }
        Act::Nav(screen) => push(sim, SimInput::Navigate { screen }),
        Act::RequestSession => push(sim, SimInput::RequestSession),
        Act::PracticeStart => {
            ui.practice = Some(PracticeStep::Listen);
            push(sim, SimInput::RequestSession);
        }
        Act::Action(id) => push(sim, SimInput::ApplyAction { action_id: id }),
        Act::Resume(id) => push(sim, SimInput::ResumeTrance { action_id: id }),
        Act::Surface => push(sim, SimInput::FireSurface),
        Act::Master(on) => push(sim, SimInput::SetToyMaster { on }),
        Act::Analytics(on) => push(sim, SimInput::SetAnalyticsEnabled { enabled: on }),
        Act::Complete => push(sim, SimInput::CompleteSession),
        Act::Ack => push(sim, SimInput::AcknowledgeAftercare),
        Act::Answer => {}
        Act::KeepPlaying => {
            ui.view = View::Game;
            ui.end_card_seen = true;
        }
        Act::Quit => {
            exit.write(AppExit::Success);
        }
    }
}

/// Refresh the snapshot from the sim; also advance the guide,
/// the chart tracker, and chapter detection off new log data.
fn refresh_snap(sim: &SimHandle, snap: &mut Snap, ui: &mut Ui, data: &GameData) {
    let world = sim.app.world();
    let core = world.resource::<SimCore>();
    snap.screen = *world.resource::<bevy_state::state::State<Screen>>().get();
    snap.consent = core.consent_given();
    snap.stage = core.state.stage();
    snap.coins = core.state.outfit_coins();
    snap.clears = core.state.clear_count();
    snap.day = core.clock.day();
    snap.slot = core.clock.slot();
    snap.slots_per_day = data.season.slots_per_day;
    snap.total_days = data.season.total_days;
    snap.xp = [
        core.state.track_xp(ResponseTrack::Gaze),
        core.state.track_xp(ResponseTrack::Rhythm),
        core.state.track_xp(ResponseTrack::Touch),
        core.state.track_xp(ResponseTrack::Voice),
    ];
    snap.freq_learned = core.state.frequency_learned();
    snap.in_session = core.in_session();
    snap.surfaced = core.surfaced();
    snap.session_closed = core.session_closed();
    snap.tier = core.session_tier();
    snap.curve = core.readout.curve;
    snap.scene_value = core.readout.scene_value;
    snap.tier_fraction = core.readout.tier_fraction;
    snap.aftercare_gate = core.aftercare_gate;
    snap.summary = core.last_summary;
    snap.master_on = core.settings.toy_master_on;
    snap.analytics_on = core.settings.analytics_enabled;
    snap.season_over = core.clock.season_over();
    snap.feed_variant = stage_variant(SurfaceKind::Feed, core.state.stage());
    for (i, app) in PhoneApp::ALL.iter().enumerate() {
        snap.hub_installed[i] = core.hub.is_installed(*app);
    }
    if let ToySlot::Recorder(events) = &core.toy
        && let Ok(events) = events.lock()
    {
        snap.last_toy = match events.last() {
            Some(ToyEvent::Pattern(strengths, ms)) => {
                format!("pattern {:?} × {} ms", strengths, ms)
            }
            Some(ToyEvent::Stop) => "STOP — output zeroed".to_string(),
            None => "silent (nothing sent)".to_string(),
        };
        let toy_len = events.len();
        if ui.practice == Some(PracticeStep::Stop)
            && toy_len > ui.toy_len
            && matches!(events.last(), Some(ToyEvent::Stop))
        {
            ui.practice = Some(PracticeStep::Overreach);
        }
        ui.toy_len = toy_len;
    }

    // New log entries drive flashes, the guide, chapter state.
    if core.log.len() > snap.log_len {
        for entry in &core.log[snap.log_len..] {
            match entry {
                LogEntry::SessionStarted { .. } => {
                    ui.sessions_seen += 1;
                    ui.chart_pos = 0.0;
                    ui.chart_live = true;
                    ui.answered.clear();
                    ui.missed.clear();
                }
                LogEntry::SurfaceFired { .. } => {
                    ui.flash = "She surfaces, laughing — the pause holds".to_string();
                    ui.flash_until = ui.time + 2.2;
                    if ui.practice == Some(PracticeStep::Surface) {
                        ui.practice = Some(PracticeStep::TryWhileSurfaced);
                    }
                }
                LogEntry::Refused { .. } => {
                    if ui.practice == Some(PracticeStep::TryWhileSurfaced) {
                        ui.practice = Some(PracticeStep::Resume);
                    }
                }
                LogEntry::Resumed { .. } => {
                    if ui.practice == Some(PracticeStep::Resume) {
                        ui.practice = Some(PracticeStep::Stop);
                    }
                }
                LogEntry::ActionApplied { action_id, .. } => {
                    if ui.practice == Some(PracticeStep::Listen) && action_id == "listen-with-her" {
                        ui.practice = Some(PracticeStep::Surface);
                    }
                }
                LogEntry::ComfortLimited { .. } => {
                    ui.flash = "Her stop. The session ends — aftercare is owed".to_string();
                    ui.flash_until = ui.time + 2.6;
                    ui.chart_live = false;
                    if ui.practice == Some(PracticeStep::Overreach) {
                        ui.practice = None;
                        ui.practice_done = true;
                    }
                }
                LogEntry::TierUnlocked { tier, .. } => {
                    ui.flash = format!("Tier {tier} opens");
                    ui.flash_until = ui.time + 1.8;
                }
                LogEntry::CapstoneUnlocked { track, .. } => {
                    ui.flash = format!("Capstone: {}", track_name(*track));
                    ui.flash_until = ui.time + 1.8;
                }
                LogEntry::FrequencyLearned => {
                    ui.flash = "Her frequency is learned".to_string();
                    ui.flash_until = ui.time + 1.8;
                }
                LogEntry::Completed { .. } => {
                    ui.chart_live = false;
                }
                _ => {}
            }
        }
        snap.log_len = core.log.len();
        snap.log_tail = core.log.iter().rev().take(6).map(fmt_log).collect();
        snap.log_tail.reverse();
    }

    // Misses: a note whose beat has fully passed unplayed.
    if ui.chart_live && snap.in_session {
        let perceived = ui.chart_pos + RENDER_LAG_STEPS;
        for note in &data.chart.notes {
            let beat_end = f64::from(note.beat) * STEPS_PER_BEAT + STEPS_PER_BEAT - 1.0;
            if !ui.answered.contains(&note.beat)
                && !ui.missed.contains(&note.beat)
                && perceived > beat_end
            {
                ui.missed.insert(note.beat);
                ui.flash = format!("Beat {}: unanswered — a low thud answers", note.beat);
                ui.flash_until = ui.time + 1.4;
            }
        }
        if ui.chart_pos > f64::from(data.chart.total_beats) * STEPS_PER_BEAT {
            ui.chart_live = false;
        }
    }

    // Chapter boundary (D-181 as amended 2026-12-12):
    // Session B banked (the second clear), stage advanced
    // past Unaware, player back at the hub.
    if !ui.chapter_done && snap.clears >= 2 && snap.stage != W5Stage::Unaware {
        ui.chapter_done = true;
    }
    if ui.chapter_done
        && !ui.end_card_seen
        && ui.view == View::Game
        && snap.screen == Screen::Hub
        && snap.consent
    {
        ui.view = View::EndCard;
    }
}

// ----------------------------------------------------------------
// Skins: procedural textures for the presentation pass. Every
// surface the first build drew as a flat bordered rect is now
// a small rasterised skin — gradients, rounded corners, a lit
// rim — generated once at startup from the book theme's own
// palette. No new assets and no new crates; the only new
// files are the two font families (see setup).

fn hex3(hex: u32) -> (f32, f32, f32) {
    (
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    )
}

fn mix3(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn mul3(a: (f32, f32, f32), m: f32) -> (f32, f32, f32) {
    ((a.0 * m).min(1.0), (a.1 * m).min(1.0), (a.2 * m).min(1.0))
}

/// Re-encode an rgb triple as a hex colour.
fn enc3(c: (f32, f32, f32)) -> u32 {
    ((c.0.min(1.0) * 255.0) as u32) << 16
        | ((c.1.min(1.0) * 255.0) as u32) << 8
        | (c.2.min(1.0) * 255.0) as u32
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn make_image(w: u32, h: u32, px: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// Signed distance to a rounded rect centred on the origin.
fn rr_sdf(x: f32, y: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = x.abs() - (hw - r);
    let qy = y.abs() - (hh - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// A rounded-rect skin: vertical gradient (top colour at the
/// top), an anti-aliased silhouette, a lit rim just inside
/// the edge, and an optional sheen fading down from the top.
fn rounded_skin(
    w: u32,
    h: u32,
    radius: f32,
    grad: (u32, u32),
    rim: (u32, f32),
    alpha: f32,
    sheen: f32,
) -> Image {
    let top = hex3(grad.0);
    let bottom = hex3(grad.1);
    let rim = hex3(rim.0);
    let rim_strength = rim.1;
    let mut px = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        let v = row as f32 / (h - 1).max(1) as f32; // 0 at the top
        for colx in 0..w {
            let x = colx as f32 - w as f32 / 2.0 + 0.5;
            let y = h as f32 / 2.0 - row as f32 - 0.5;
            let d = rr_sdf(x, y, w as f32 / 2.0, h as f32 / 2.0, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let mut c = mix3(top, bottom, v);
            if d > -2.6 {
                c = mix3(c, rim, (1.0 - (-d) / 2.6) * rim_strength);
            }
            if sheen > 0.0 && d < -2.6 {
                let s = sheen * (1.0 - v) * (1.0 - v);
                c = (c.0 + s, c.1 + s, c.2 + s);
            }
            let i = ((row * w + colx) * 4) as usize;
            px[i] = (c.0.min(1.0) * 255.0) as u8;
            px[i + 1] = (c.1.min(1.0) * 255.0) as u8;
            px[i + 2] = (c.2.min(1.0) * 255.0) as u8;
            px[i + 3] = (cov * alpha * 255.0) as u8;
        }
    }
    make_image(w, h, px)
}

/// The full-frame backdrop: plum-black falloff, a violet
/// bloom behind her portrait, a magenta warmth low right, a
/// whisper of gold high right, and a vignette.
/// One backdrop glow: (centre x, centre y, radius, strength,
/// tint) in backdrop-pixel space.
type GlowSpec = (f32, f32, f32, f32, (f32, f32, f32));

fn backdrop_skin() -> Image {
    let (w, h) = (1280u32, 720u32);
    let top = mul3(hex3(BG), 1.35);
    let bottom = mul3(hex3(BG), 0.55);
    let mut px = vec![0u8; (w * h * 4) as usize];
    let glows: [GlowSpec; 3] = [
        (320.0, 320.0, 470.0, 0.50, hex3(0x5a2a78)),
        (1100.0, 660.0, 540.0, 0.30, hex3(0x6e1f47)),
        (900.0, 90.0, 400.0, 0.10, hex3(0x8a6428)),
    ];
    for row in 0..h {
        let v = row as f32 / (h - 1) as f32;
        for colx in 0..w {
            let (x, y) = (colx as f32, row as f32);
            let mut c = mix3(top, bottom, v);
            for (gx, gy, r, strength, gc) in glows {
                let d = ((x - gx) * (x - gx) + (y - gy) * (y - gy)).sqrt();
                let f = (1.0 - d / r).max(0.0);
                let f = f * f * strength;
                c = (c.0 + gc.0 * f, c.1 + gc.1 * f, c.2 + gc.2 * f);
            }
            let dx = (x - 640.0) / 780.0;
            let dy = (y - 360.0) / 780.0;
            let nd = (dx * dx + dy * dy).sqrt();
            let vig = 1.0 - 0.38 * smoothstep(0.45, 1.0, nd);
            let i = ((row * w + colx) * 4) as usize;
            px[i] = (c.0.min(1.0) * vig * 255.0) as u8;
            px[i + 1] = (c.1.min(1.0) * vig * 255.0) as u8;
            px[i + 2] = (c.2.min(1.0) * vig * 255.0) as u8;
            px[i + 3] = 255;
        }
    }
    make_image(w, h, px)
}

/// A soft violet halo sprite, laid behind the portrait.
fn glow_skin() -> Image {
    let (w, h) = (520u32, 700u32);
    let tint = hex3(0x9a6bff);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        for colx in 0..w {
            let dx = (colx as f32 - w as f32 / 2.0) / (w as f32 / 2.0);
            let dy = (row as f32 - h as f32 / 2.0) / (h as f32 / 2.0);
            let d = (dx * dx + dy * dy).sqrt();
            let f = (1.0 - d).max(0.0);
            let i = ((row * w + colx) * 4) as usize;
            px[i] = (tint.0 * 255.0) as u8;
            px[i + 1] = (tint.1 * 255.0) as u8;
            px[i + 2] = (tint.2 * 255.0) as u8;
            px[i + 3] = (f * f * 0.34 * 255.0) as u8;
        }
    }
    make_image(w, h, px)
}

/// The portrait in its frame: the asset cover-cropped into a
/// large rounded rectangle with a hairline light rim — the
/// image full-bleed within its frame, part of the composition
/// rather than a boxed inset. (The asset file is untouched;
/// this display texture is derived from it at startup.)
fn portrait_frame_skin() -> Image {
    let (w, h) = (800u32, 1360u32);
    let scale = (w as f32 / PORTRAIT_W as f32).max(h as f32 / PORTRAIT_H as f32);
    let (ox, oy) = (
        (PORTRAIT_W as f32 * scale - w as f32) / 2.0,
        (PORTRAIT_H as f32 * scale - h as f32) / 2.0,
    );
    let rim = hex3(0xe8d8e8);
    let sample = |cx: u32, cy: u32, ch: usize| -> f32 {
        f32::from(PORTRAIT_RGBA[((cy * PORTRAIT_W + cx) * 4) as usize + ch])
    };
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let d = rr_sdf(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, 56.0);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let sx = ((x as f32 + ox) / scale).clamp(0.0, (PORTRAIT_W - 1) as f32);
            let sy = ((y as f32 + oy) / scale).clamp(0.0, (PORTRAIT_H - 1) as f32);
            let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
            let (x1, y1) = ((x0 + 1).min(PORTRAIT_W - 1), (y0 + 1).min(PORTRAIT_H - 1));
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            let rim_t = smoothstep(3.0, 0.5, d.abs()) * 0.22;
            let i = ((y * w + x) * 4) as usize;
            for ch in 0..3 {
                let v = (sample(x0, y0, ch) * (1.0 - fx) + sample(x1, y0, ch) * fx) * (1.0 - fy)
                    + (sample(x0, y1, ch) * (1.0 - fx) + sample(x1, y1, ch) * fx) * fy;
                let rc = [rim.0, rim.1, rim.2][ch] * 255.0;
                px[i + ch] = (v + (rc - v) * rim_t) as u8;
            }
            px[i + 3] = (sample(x0, y0, 3) * cov) as u8;
        }
    }
    make_image(w, h, px)
}

/// The accent diamond that marks a heading.
fn diamond_skin() -> Image {
    let (w, h) = (36u32, 36u32);
    let top = hex3(0xffe08f);
    let bottom = hex3(GOLD);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let d = (x as f32 - 17.5).abs() + (y as f32 - 17.5).abs();
            let cov = (13.5 - d).clamp(0.0, 1.0);
            let glow = ((19.0 - d) / 19.0).clamp(0.0, 1.0).powf(2.0) * 0.22;
            let a = cov.max(glow);
            if a <= 0.0 {
                continue;
            }
            let t = y as f32 / (h - 1) as f32;
            let i = ((y * w + x) * 4) as usize;
            px[i] = ((bottom.0 + (top.0 - bottom.0) * t) * 255.0) as u8;
            px[i + 1] = ((bottom.1 + (top.1 - bottom.1) * t) * 255.0) as u8;
            px[i + 2] = ((bottom.2 + (top.2 - bottom.2) * t) * 255.0) as u8;
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    make_image(w, h, px)
}

/// The accent-filled circle a numbered step sits in.
fn circle_skin() -> Image {
    let (w, h) = (48u32, 48u32);
    let top = hex3(0xffe08f);
    let bottom = hex3(GOLD);
    let rim = hex3(0xfff6d8);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - 23.5;
            let dy = y as f32 - 23.5;
            let d = (dx * dx + dy * dy).sqrt() - 22.0;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let t = y as f32 / (h - 1) as f32;
            let mut c = (
                bottom.0 + (top.0 - bottom.0) * t,
                bottom.1 + (top.1 - bottom.1) * t,
                bottom.2 + (top.2 - bottom.2) * t,
            );
            let rim_t = smoothstep(2.5, 0.5, d.abs()) * 0.5;
            c = (
                c.0 + (rim.0 - c.0) * rim_t,
                c.1 + (rim.1 - c.1) * rim_t,
                c.2 + (rim.2 - c.2) * rim_t,
            );
            let i = ((y * w + x) * 4) as usize;
            px[i] = (c.0 * 255.0) as u8;
            px[i + 1] = (c.1 * 255.0) as u8;
            px[i + 2] = (c.2 * 255.0) as u8;
            px[i + 3] = (cov * 255.0) as u8;
        }
    }
    make_image(w, h, px)
}

/// The thin progress bar's fill: gold, softening at its tip.
fn bar_fill_skin() -> Image {
    let (w, h) = (128u32, 6u32);
    let a = hex3(GOLD);
    let b = hex3(0xffe08f);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let d = rr_sdf(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, 3.0);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let u = x as f32 / (w - 1) as f32;
            let tip = smoothstep(1.0, 0.9, u);
            let i = ((y * w + x) * 4) as usize;
            px[i] = ((a.0 + (b.0 - a.0) * u) * 255.0) as u8;
            px[i + 1] = ((a.1 + (b.1 - a.1) * u) * 255.0) as u8;
            px[i + 2] = ((a.2 + (b.2 - a.2) * u) * 255.0) as u8;
            px[i + 3] = (cov * tip * 255.0) as u8;
        }
    }
    make_image(w, h, px)
}

/// A gold rule that fades at both ends (headings' hairline).
fn hairline_skin() -> Image {
    let (w, h) = (512u32, 4u32);
    let gold = hex3(GOLD);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        for colx in 0..w {
            let u = colx as f32 / (w - 1) as f32;
            let a = (u * std::f32::consts::PI).sin().powf(1.6) * 0.6;
            let i = ((row * w + colx) * 4) as usize;
            px[i] = (gold.0 * 255.0) as u8;
            px[i + 1] = (gold.1 * 255.0) as u8;
            px[i + 2] = (gold.2 * 255.0) as u8;
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    make_image(w, h, px)
}

/// The beat lane's hit line: gold, fading at both ends.
fn hitline_skin() -> Image {
    let (w, h) = (8u32, 56u32);
    let gold = hex3(GOLD);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        let v = row as f32 / (h - 1) as f32;
        let a = (v * std::f32::consts::PI).sin().powf(0.8);
        for colx in 0..w {
            let i = ((row * w + colx) * 4) as usize;
            px[i] = (gold.0 * 255.0) as u8;
            px[i + 1] = (gold.1 * 255.0) as u8;
            px[i + 2] = (gold.2 * 255.0) as u8;
            px[i + 3] = (a * 255.0) as u8;
        }
    }
    make_image(w, h, px)
}

fn tone_key(tone: Tone) -> u8 {
    match tone {
        Tone::Normal => 0,
        Tone::Guide => 1,
        Tone::Safety => 2,
        Tone::Dim => 3,
    }
}

/// A button skin at the button's exact size, cached: pill
/// radius, a gradient derived from the tone's palette colour,
/// a lit rim; hover brightens both. The guide tone is the
/// accent itself — a gold fill; the ordinary tone is a dark
/// translucent pill with a hairline rim; safety keeps its
/// warning red (a functional colour, not an accent).
fn btn_skin_tex(w: u32, h: u32, tone: Tone, hover: bool) -> Image {
    let (top, bottom, rim, rim_s, alpha) = match tone {
        Tone::Normal | Tone::Dim => {
            let b = hex3(BTN);
            (mul3(b, 1.32), mul3(b, 0.74), 0xe8d8e8, 0.20f32, 0.92f32)
        }
        Tone::Guide => {
            let g = hex3(GOLD);
            (mul3(g, 1.06), mul3(g, 0.78), 0xfff6d8, 0.70, 1.0)
        }
        Tone::Safety => {
            let s = hex3(BTN_SAFETY);
            (mul3(s, 1.32), mul3(s, 0.74), 0xff9d94, 0.50, 1.0)
        }
    };
    let (top, bottom, rim_s) = if hover {
        (
            mul3(top, 1.22),
            mul3(bottom, 1.22),
            (rim_s * 1.3f32).min(0.9f32),
        )
    } else {
        (top, bottom, rim_s)
    };
    rounded_skin(
        w.max(4),
        h.max(4),
        h as f32 * 0.32,
        (enc3(top), enc3(bottom)),
        (rim, rim_s),
        alpha,
        0.045,
    )
}

#[derive(Resource)]
struct Skins {
    hairline: Handle<Image>,
    strip_refusal: Handle<Image>,
    strip_readout: Handle<Image>,
    diamond: Handle<Image>,
    circle: Handle<Image>,
    bar_bg: Handle<Image>,
    bar_fill: Handle<Image>,
    notes: [Handle<Image>; 3],
    btns: std::collections::HashMap<(u32, u32, u8, bool), Handle<Image>>,
}

fn btn_image(images: &mut Assets<Image>, skins: &mut Skins, b: &Btn, hover: bool) -> Handle<Image> {
    let key = (
        b.size.x.round() as u32,
        b.size.y.round() as u32,
        tone_key(b.tone),
        hover && b.tone != Tone::Dim,
    );
    skins
        .btns
        .entry(key)
        .or_insert_with(|| images.add(btn_skin_tex(key.0, key.1, b.tone, key.3)))
        .clone()
}

fn setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    // Faces (presentation pass): Montserrat Bold — a bold
    // geometric sans — carries the headings; Source Sans 3
    // carries body copy and emphasis. Both families are
    // SIL OFL 1.1; the licence texts ship beside the fonts
    // in assets/fonts/.
    let display: Handle<Font> = asset_server.load("fonts/Montserrat-Bold.ttf");
    let regular: Handle<Font> = asset_server.load("fonts/SourceSans3-Regular.ttf");
    let semibold: Handle<Font> = asset_server.load("fonts/SourceSans3-SemiBold.ttf");
    commands.insert_resource(FontRes {
        display,
        regular: regular.clone(),
        semibold: semibold.clone(),
    });

    // The stage skins (see the Skins section).
    let backdrop = images.add(backdrop_skin());
    let glow = images.add(glow_skin());
    let wash = images.add(rounded_skin(
        852,
        676,
        26.0,
        (enc3(mul3(hex3(PANEL), 1.18)), enc3(mul3(hex3(PANEL), 0.62))),
        (0xe8d8e8, 0.16),
        0.96,
        0.05,
    ));
    let hairline = images.add(hairline_skin());
    let strip_refusal = images.add(rounded_skin(
        736,
        44,
        12.0,
        (0x1d0f18, 0x12070f),
        (VIOLET, 0.30),
        0.92,
        0.0,
    ));
    let strip_readout = images.add(rounded_skin(
        752,
        64,
        14.0,
        (0x1d0f18, 0x12070f),
        (VIOLET, 0.30),
        0.92,
        0.0,
    ));
    let lane_tex = images.add(rounded_skin(
        780,
        56,
        14.0,
        (0x14070f, 0x0a0408),
        (VIOLET, 0.20),
        0.97,
        0.0,
    ));
    let hitline = images.add(hitline_skin());
    let notes = [
        images.add(rounded_skin(
            20,
            42,
            8.0,
            (0xffe9a8, 0xe8a93d),
            (0xfff6d8, 0.85),
            1.0,
            0.12,
        )),
        images.add(rounded_skin(
            20,
            42,
            8.0,
            (0xc9b0ff, 0x7a4fe0),
            (0xe6dcff, 0.80),
            1.0,
            0.12,
        )),
        images.add(rounded_skin(
            20,
            42,
            8.0,
            (0xcf6a62, 0x7e2626),
            (0xffb0a6, 0.60),
            1.0,
            0.12,
        )),
    ];
    // Her portrait (provisional keeper candidate C1 — see the
    // commission report; the swap point is this one texture),
    // presented in its rounded frame (portrait_frame_skin).
    let portrait = images.add(portrait_frame_skin());
    let diamond = images.add(diamond_skin());
    let circle = images.add(circle_skin());
    let bar_bg = images.add(rounded_skin(
        752,
        6,
        3.0,
        (0x120812, 0x120812),
        (0xe8d8e8, 0.10),
        0.9,
        0.0,
    ));
    let bar_fill = images.add(bar_fill_skin());
    commands.insert_resource(Skins {
        hairline: hairline.clone(),
        strip_refusal,
        strip_readout,
        diamond,
        circle,
        bar_bg,
        bar_fill,
        notes: notes.clone(),
        btns: std::collections::HashMap::new(),
    });

    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
    ));
    // The stage: backdrop, her halo, the content wash.
    commands.spawn((
        Sprite {
            image: backdrop,
            custom_size: Some(Vec2::new(1280.0, 720.0)),
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, -10.0),
        ConsentDressing,
    ));
    commands.spawn((
        Sprite {
            image: glow,
            custom_size: Some(Vec2::new(580.0, 760.0)),
            ..default()
        },
        Transform::from_xyz(-440.0, 0.0, -9.0),
        ConsentDressing,
    ));
    commands.spawn((
        Sprite {
            image: wash.clone(),
            custom_size: Some(Vec2::new(852.0, 676.0)),
            ..default()
        },
        Transform::from_xyz(CX, 4.0, -6.0),
        ConsentDressing,
    ));
    commands.spawn((
        Sprite {
            image: portrait,
            custom_size: Some(Vec2::new(400.0, 680.0)),
            ..default()
        },
        Transform::from_xyz(-440.0, 0.0, -3.0),
        Stage::Portrait,
    ));
    // Beat lane furniture: the track + the hit line.
    commands.spawn((
        Sprite {
            image: lane_tex,
            custom_size: Some(Vec2::new(780.0, 56.0)),
            ..default()
        },
        Transform::from_xyz(-230.0, -302.0, -2.0),
        Stage::Lane(0),
        Visibility::Hidden,
    ));
    commands.spawn((
        Sprite {
            image: hitline,
            custom_size: Some(Vec2::new(8.0, 56.0)),
            ..default()
        },
        Transform::from_xyz(-520.0, -302.0, -1.0),
        Stage::Lane(1),
        Visibility::Hidden,
    ));
    // Pools.
    for i in 0..BTN_POOL {
        commands.spawn((
            Sprite {
                image: wash.clone(),
                custom_size: Some(Vec2::new(100.0, 46.0)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, 1.0),
            Stage::Btn(i),
            Visibility::Hidden,
        ));
        commands.spawn((
            Text2d::new(""),
            TextFont {
                font: semibold.clone().into(),
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(col(INK)),
            bevy::sprite::Anchor::CENTER,
            Transform::from_xyz(0.0, 0.0, 2.0),
            Stage::BtnText(i),
            Visibility::Hidden,
        ));
    }
    for i in 0..LINE_POOL {
        commands.spawn((
            Text2d::new(""),
            TextFont {
                font: regular.clone().into(),
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(col(INK)),
            bevy::sprite::Anchor::CENTER_LEFT,
            Transform::from_xyz(0.0, 0.0, 2.0),
            Stage::Line(i),
            Visibility::Hidden,
        ));
    }
    for i in 0..NOTE_POOL {
        commands.spawn((
            Sprite {
                image: notes[0].clone(),
                custom_size: Some(Vec2::new(20.0, 42.0)),
                ..default()
            },
            Transform::from_xyz(0.0, -302.0, 0.0),
            Stage::Note(i),
            Visibility::Hidden,
        ));
    }
    for i in 0..DECO_POOL {
        commands.spawn((
            Sprite {
                image: hairline.clone(),
                custom_size: Some(Vec2::new(100.0, 3.0)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, -1.0),
            Stage::Deco(i),
            Visibility::Hidden,
        ));
    }

    // --- The 3D scene (Phase 1 of the 3D conversion) ---
    // A real-time room + character behind the 2D UI, visible
    // only in the consent view (see `sync_scene_vis`). The
    // GLBs are placeholder art under their final names in
    // assets/3d/; final art replaces them in place.
    let room_scene = asset_server.load(GltfAssetLabel::Scene(0).from_asset("3d/room.glb"));
    let char_scene = asset_server.load(GltfAssetLabel::Scene(0).from_asset("3d/kaisa.glb"));
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 0,
            clear_color: ClearColorConfig::Custom(col(BG)),
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 40.0_f32.to_radians(),
            ..default()
        }),
        AmbientLight {
            color: Color::srgb(0.50, 0.38, 0.52),
            brightness: 230.0,
            ..default()
        },
        Transform::from_translation(CAM3D_EYE).looking_at(CAM3D_TARGET, Vec3::Y),
        Cam3d,
    ));
    commands
        .spawn((Scene3dRoot, Transform::default(), Visibility::Hidden))
        .with_children(|root| {
            root.spawn(WorldAssetRoot(room_scene));
            root.spawn((
                Char3dRoot,
                Transform::from_translation(CHAR3D_BASE)
                    .with_rotation(Quat::from_rotation_y(CHAR3D_ROT_Y)),
            ))
            .with_children(|c| {
                c.spawn(WorldAssetRoot(char_scene));
            });
            // One warm key from the window side (left-rear).
            root.spawn((
                DirectionalLight {
                    color: Color::srgb(1.0, 0.82, 0.58),
                    illuminance: 1800.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(-3.0, 2.6, -1.2).looking_at(Vec3::new(1.2, 0.9, -1.6), Vec3::Y),
            ));
            // A soft warm fill in front of her, between
            // camera and character: lifts her vertex
            // colours without washing the room.
            root.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.80, 0.62),
                    intensity: 10.0,
                    range: 6.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(1.0, 1.4, 0.6),
            ));
            // One warm point at the lamp globe.
            root.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.72, 0.42),
                    intensity: 22.0,
                    range: 7.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(2.9, 1.5, -2.2),
            ));
        });
}

fn cursor_world(
    windows: &Query<&Window, With<PrimaryWindow>>,
    camera: &Query<(&Camera, &GlobalTransform), With<Camera2d>>,
) -> Option<Vec2> {
    let window = windows.single().ok()?;
    let cursor = window.cursor_position()?;
    let (cam, gt) = camera.single().ok()?;
    cam.viewport_to_world_2d(gt, cursor).ok()
}

fn handle_pointer(
    windows: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    model: Res<UiModel>,
    mut ui: ResMut<Ui>,
    mut pending: ResMut<Pending>,
) {
    let world = cursor_world(&windows, &camera);
    ui.hover_idx = world.and_then(|p| {
        model
            .btns
            .iter()
            .enumerate()
            .rev()
            .find(|(_, b)| {
                (p.x - b.center.x).abs() <= b.size.x / 2.0
                    && (p.y - b.center.y).abs() <= b.size.y / 2.0
            })
            .map(|(i, _)| i)
    });
    if mouse.just_pressed(MouseButton::Left)
        && let Some(i) = ui.hover_idx
        && let Some(b) = model.btns.get(i)
    {
        pending.0.push_back(b.act.clone());
    }
    if keys.just_pressed(KeyCode::Space) && model.btns.iter().any(|b| b.act == Act::Answer) {
        pending.0.push_back(Act::Answer);
    }
}

/// The autoplay state machine (screenshot/smoke harness):
/// walks the guided route with human-plausible pauses, and
/// answers chart notes as they reach the line.
fn autoplay_step(
    sim: &mut SimHandle,
    snap: &Snap,
    ui: &mut Ui,
    data: &GameData,
    dt: f64,
    pending: &mut Pending,
) {
    let stage = format!(
        "{:?}/{:?}/{:?}/{}/{}",
        ui.view, snap.screen, ui.practice, ui.practice_done, snap.clears
    );
    if stage != ui.auto_stage {
        ui.auto_stage = stage;
        ui.auto_t = 0.0;
        ui.auto_fired.clear();
    }
    ui.auto_t += dt;
    let t = ui.auto_t;
    let fire = |ui: &mut Ui, key: usize, pending: &mut Pending, act: Act| {
        if ui.auto_fired.insert(key) {
            pending.0.push_back(act);
        }
    };
    match ui.view {
        View::Welcome => {
            if t > 1.4 {
                fire(ui, 1, pending, Act::Begin);
            }
        }
        View::Consent => {
            if t > 3.8 {
                fire(ui, 2, pending, Act::Consent);
            }
        }
        View::EndCard => {}
        View::Game => match snap.screen {
            Screen::Hub => {
                if !ui.practice_done && snap.clears == 0 && t > 1.4 {
                    fire(ui, 1, pending, Act::PracticeStart);
                } else if snap.clears < 2 && t > 1.4 {
                    // The loop's current entry: Session A
                    // after practice, Session B after A.
                    fire(ui, 1, pending, Act::RequestSession);
                }
            }
            Screen::InSession => {
                if ui.practice.is_some() {
                    if t > 1.7 {
                        let (btns, _, _) = build_ui(snap, ui, data);
                        if let Some(b) = btns.iter().find(|b| b.id == "guide") {
                            let act = b.act.clone();
                            fire(ui, 1, pending, act);
                        }
                    }
                } else {
                    if !snap.master_on && t > 0.5 {
                        fire(ui, 1, pending, Act::Master(true));
                    }
                    for (key, at) in [(2usize, 0.8), (3, 1.1), (4, 1.4)] {
                        if t > at {
                            fire(ui, key, pending, Act::Action("listen-with-her".to_string()));
                        }
                    }
                    if ui.chart_live {
                        let perceived = ui.chart_pos + RENDER_LAG_STEPS;
                        let due = data.chart.notes.iter().any(|n| {
                            !ui.answered.contains(&n.beat)
                                && perceived >= f64::from(n.beat) * STEPS_PER_BEAT - 3.0
                                && perceived <= f64::from(n.beat) * STEPS_PER_BEAT + 6.0
                        });
                        if due {
                            do_answer(sim, ui, data);
                        }
                    } else if ui.chart_pos > 100.0 && !snap.session_closed {
                        fire(ui, 9, pending, Act::Complete);
                    }
                }
            }
            Screen::Summary | Screen::Aftercare if t > 2.4 => {
                fire(ui, 1, pending, Act::Ack);
            }
            _ => {}
        },
    }
}

fn drive_sim(
    time: Res<Time>,
    mut sim: NonSendMut<SimHandle>,
    mut snap: ResMut<Snap>,
    mut ui: ResMut<Ui>,
    data: Res<PlayData>,
    mut pending: ResMut<Pending>,
    mut exit: MessageWriter<AppExit>,
) {
    let dt = f64::from(time.delta_secs().min(0.1));
    ui.time += dt;
    if ui.autoplay {
        autoplay_step(&mut sim, &snap, &mut ui, &data.data, dt, &mut pending);
    }
    while let Some(act) = pending.0.pop_front() {
        if act == Act::Answer {
            do_answer(&mut sim, &mut ui, &data.data);
        } else {
            apply_act(act, &mut sim, &mut ui, &mut exit);
        }
    }
    sim.accumulator += dt;
    let steps = (sim.accumulator * STEPS_PER_SECOND) as u64;
    if steps > 0 {
        sim.accumulator -= steps as f64 / STEPS_PER_SECOND;
        let chart_running = snap.in_session && !snap.surfaced && !snap.session_closed;
        run_ticks(&mut sim.app, steps);
        if chart_running && ui.chart_live {
            ui.chart_pos += steps as f64;
        }
    }
    refresh_snap(&sim, &mut snap, &mut ui, &data.data);
    let phase = match ui.view {
        View::Welcome => "welcome",
        View::Consent => "consent",
        View::EndCard => "endcard",
        View::Game => match snap.screen {
            Screen::InSession => "session",
            Screen::Summary => "summary",
            Screen::Aftercare => "aftercare",
            _ => "hub",
        },
    };
    if phase != ui.last_phase_printed {
        println!("PHASE {phase}");
        ui.last_phase_printed = phase.to_string();
    }
}

/// The text-pool query, factored for clippy's complexity cap.
type TextStageQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Stage,
        &'static mut Text2d,
        &'static mut TextFont,
        &'static mut TextColor,
        &'static mut Transform,
        &'static mut Visibility,
        &'static mut bevy::sprite::Anchor,
    ),
    Without<Sprite>,
>;

/// The skin-side system parameters, bundled (the clippy
/// argument cap is the house style; Bevy's SystemParam is
/// the sanctioned bundle).
#[derive(SystemParam)]
struct SkinSys<'w> {
    fonts: Res<'w, FontRes>,
    images: ResMut<'w, Assets<Image>>,
    skins: ResMut<'w, Skins>,
}

fn sync_visuals(
    mut sys: SkinSys,
    snap: Res<Snap>,
    ui: Res<Ui>,
    data: Res<PlayData>,
    mut model: ResMut<UiModel>,
    mut sprite_q: Query<(&Stage, &mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    mut text_q: TextStageQuery,
) {
    let (btns, lines, decos) = build_ui(&snap, &ui, &data.data);
    model.btns.clone_from(&btns);
    model.decos.clone_from(&decos);
    let lane_on = ui.view == View::Game
        && snap.screen == Screen::InSession
        && (ui.chart_live || ui.chart_pos > 0.0)
        && ui.practice.is_none();
    let perceived = ui.chart_pos + RENDER_LAG_STEPS;

    for (stage, mut sprite, mut transform, mut vis) in &mut sprite_q {
        match stage {
            Stage::Btn(i) => match btns.get(*i) {
                Some(b) => {
                    *vis = Visibility::Inherited;
                    transform.translation = Vec3::new(b.center.x, b.center.y, 1.0);
                    sprite.custom_size = Some(b.size);
                    sprite.image =
                        btn_image(&mut sys.images, &mut sys.skins, b, ui.hover_idx == Some(*i));
                    sprite.color = if b.tone == Tone::Dim {
                        Color::WHITE.with_alpha(0.6)
                    } else {
                        Color::WHITE
                    };
                }
                None => *vis = Visibility::Hidden,
            },
            Stage::Note(i) => match data.data.chart.notes.get(*i) {
                Some(note) if lane_on => {
                    let dx = (f64::from(note.beat) * STEPS_PER_BEAT - perceived) * 1.6;
                    if dx.abs() < 620.0 {
                        *vis = Visibility::Inherited;
                        transform.translation.x = -520.0 + dx as f32;
                        sprite.custom_size = Some(Vec2::new(20.0, 42.0));
                        sprite.image = if ui.answered.contains(&note.beat) {
                            sys.skins.notes[1].clone()
                        } else if ui.missed.contains(&note.beat) {
                            sys.skins.notes[2].clone()
                        } else {
                            sys.skins.notes[0].clone()
                        };
                        sprite.color = if dx.abs() < 24.0
                            && !ui.answered.contains(&note.beat)
                            && !ui.missed.contains(&note.beat)
                        {
                            Color::srgb(1.35, 1.3, 1.15)
                        } else {
                            Color::WHITE
                        };
                    } else {
                        *vis = Visibility::Hidden;
                    }
                }
                _ => *vis = Visibility::Hidden,
            },
            Stage::Lane(_) => {
                *vis = if lane_on {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
            Stage::Deco(i) => match decos.get(*i) {
                Some(d) => {
                    *vis = Visibility::Inherited;
                    transform.translation = Vec3::new(d.center.x, d.center.y, -1.0);
                    sprite.custom_size = Some(d.size);
                    sprite.image = match d.skin {
                        DecoSkin::Hairline => sys.skins.hairline.clone(),
                        DecoSkin::StripRefusal => sys.skins.strip_refusal.clone(),
                        DecoSkin::StripReadout => sys.skins.strip_readout.clone(),
                        DecoSkin::Diamond => sys.skins.diamond.clone(),
                        DecoSkin::Circle => sys.skins.circle.clone(),
                        DecoSkin::BarBg => sys.skins.bar_bg.clone(),
                        DecoSkin::BarFill => sys.skins.bar_fill.clone(),
                    };
                    sprite.color = Color::WHITE;
                }
                None => *vis = Visibility::Hidden,
            },
            Stage::Portrait => {
                // In the consent view the 3D character
                // replaces the 2D portrait and its frame.
                if ui.view == View::Consent {
                    *vis = Visibility::Hidden;
                    continue;
                }
                *vis = Visibility::Inherited;
                // Her breathing: a presentation-layer
                // transform of the still portrait (reported
                // as such — it is not character animation;
                // the keeper-gated idle is future work).
                let breath = (ui.time * std::f64::consts::TAU * 0.22).sin();
                let s = 1.0 + 0.006 * breath as f32;
                transform.scale = Vec3::new(s, s, 1.0);
                transform.translation.y =
                    3.0 * (ui.time * std::f64::consts::TAU * 0.22 + 0.6).sin() as f32;
                sprite.color = if snap.surfaced {
                    Color::srgb(1.0, 0.88, 0.82)
                } else if snap.screen == Screen::Aftercare {
                    Color::srgb(0.84, 0.86, 0.98)
                } else {
                    Color::WHITE
                };
            }
            Stage::BtnText(_) | Stage::Line(_) => {}
        }
    }
    for (stage, mut text, mut font, mut color, mut transform, mut vis, mut anchor) in &mut text_q {
        match stage {
            Stage::BtnText(i) => match btns.get(*i) {
                Some(b) => {
                    *vis = Visibility::Inherited;
                    if text.0 != b.label {
                        text.0 = b.label.clone();
                    }
                    font.font = sys.fonts.semibold.clone().into();
                    font.font_size = FontSize::Px(if b.id == "act" { 14.5 } else { 16.5 });
                    color.0 = col(match b.tone {
                        // Dark ink on the accent fill.
                        Tone::Guide => 0x2a1421,
                        Tone::Dim => DIM,
                        _ => INK,
                    });
                    transform.translation = Vec3::new(b.center.x, b.center.y, 2.0);
                }
                None => *vis = Visibility::Hidden,
            },
            Stage::Line(i) => match lines.get(*i) {
                Some(l) => {
                    *vis = Visibility::Inherited;
                    if text.0 != l.text {
                        text.0 = l.text.clone();
                    }
                    font.font = match l.face {
                        Face::Display => sys.fonts.display.clone().into(),
                        Face::Semi => sys.fonts.semibold.clone().into(),
                        Face::Body => sys.fonts.regular.clone().into(),
                    };
                    font.font_size = FontSize::Px(l.size);
                    color.0 = col(l.color);
                    *anchor = if l.centered {
                        bevy::sprite::Anchor::CENTER
                    } else {
                        bevy::sprite::Anchor::CENTER_LEFT
                    };
                    transform.translation = Vec3::new(l.pos.x, l.pos.y, 2.0);
                }
                None => *vis = Visibility::Hidden,
            },
            _ => {}
        }
    }
}

/// The scene/dressing visibility query, factored for
/// clippy's complexity cap (the TextStageQuery pattern).
type SceneVisQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Visibility, Has<Scene3dRoot>),
    Or<(With<Scene3dRoot>, With<ConsentDressing>)>,
>;

/// Consent-view gating for the 3D conversion: the 3D scene
/// root is visible only while the consent view is active,
/// and the 2D stage dressing (backdrop, halo, wash) is
/// visible only while it is not. (The portrait sprite is
/// gated in `sync_visuals`, with the rest of the stage.)
fn sync_scene_vis(ui: Res<Ui>, mut q: SceneVisQuery) {
    let consent = ui.view == View::Consent;
    for (mut vis, is_scene) in &mut q {
        let want = if is_scene == consent {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
    }
}

/// The living still: while the consent view is active, the
/// character breathes (a 4.2 s cycle, millimetres of lift)
/// and the camera micro-drifts (a 20 s sway, ±0.02 rad).
/// Nothing else moves; outside the consent view the 3D
/// scene is hidden and this system does nothing.
fn living_still(
    time: Res<Time>,
    ui: Res<Ui>,
    mut char_q: Query<&mut Transform, With<Char3dRoot>>,
    mut cam_q: Query<&mut Transform, (With<Cam3d>, Without<Char3dRoot>)>,
) {
    if ui.view != View::Consent {
        return;
    }
    let t = time.elapsed_secs();
    let breath = (t * std::f32::consts::TAU / 4.2).sin();
    for mut tr in &mut char_q {
        tr.translation.y = CHAR3D_BASE.y + breath * 0.006;
        tr.scale.y = 1.0 + breath * 0.004;
    }
    let drift = (t * std::f32::consts::TAU / 20.0).sin() * 0.02;
    for mut tr in &mut cam_q {
        *tr = Transform::from_translation(CAM3D_EYE).looking_at(CAM3D_TARGET, Vec3::Y);
        tr.rotate_y(drift);
    }
}

fn on_exit(mut sim: NonSendMut<SimHandle>, mut reader: MessageReader<AppExit>) {
    for _event in reader.read() {
        if sim.saved_on_exit {
            continue;
        }
        sim.saved_on_exit = true;
        let world = sim.app.world();
        let core = world.resource::<SimCore>();
        core.emit_session_end(sim.restored_save);
        if let Some(path) = &sim.save_path {
            let snap = snapshot(core.data(), &core.state, &core.hub, &core.clock);
            if let Err(error) = write_save(path, &snap) {
                eprintln!("strobe-play: save write failed: {error}");
            }
        }
        if let Some(path) = &sim.settings_path
            && let Err(error) = core.settings.write(path)
        {
            eprintln!("strobe-play: settings write failed: {error}");
        }
    }
}

// ----------------------------------------------------------------
// main

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let autoplay = args.iter().any(|a| a == "--autoplay");
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let data_dir = arg_value(&args, "--data")
        .map(PathBuf::from)
        .or_else(|| {
            let candidates = [
                PathBuf::from("assets/data"),
                exe_dir.join("assets/data"),
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/data"),
            ];
            candidates
                .into_iter()
                .find(|c| c.join("vivienne.json").exists())
        })
        .unwrap_or_else(|| PathBuf::from("assets/data"));
    // Bevy resolves a relative asset root against the executable's
    // directory, not the cwd — canonicalize before use.
    let data_dir = std::path::absolute(&data_dir).unwrap_or(data_dir);
    let assets_dir = data_dir
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("assets"));
    let save_path = arg_value(&args, "--save")
        .map(PathBuf::from)
        .or_else(|| Some(exe_dir.join("save.json")));
    let settings_path = arg_value(&args, "--settings")
        .map(PathBuf::from)
        .or_else(|| Some(exe_dir.join("settings.json")));

    let data = match GameData::load(&data_dir) {
        Ok(data) => data,
        Err(error) => {
            eprintln!("strobe-play: data load failed: {error}");
            std::process::exit(2);
        }
    };
    let data_ui = match GameData::load(&data_dir) {
        Ok(data) => data,
        Err(error) => {
            eprintln!("strobe-play: data load failed: {error}");
            std::process::exit(2);
        }
    };
    let mut settings = settings_path
        .as_ref()
        .map(|path| PlayerSettings::load_or_default(path))
        .unwrap_or_default();
    if settings.install_id == "install-unset" {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        settings.install_id = format!("install-{seed:x}-{}", std::process::id());
    }
    let (restored, restored_save) = match &save_path {
        Some(path) => match load_save(path, &data) {
            LoadOutcome::Fresh => (None, false),
            LoadOutcome::Restored(restored) => (Some(*restored), true),
            LoadOutcome::CorruptPreserved { preserved_path } => {
                eprintln!(
                    "strobe-play: save was corrupt; preserved at {}; starting fresh",
                    preserved_path.display()
                );
                (None, false)
            }
        },
        None => (None, false),
    };
    let toy_events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sim_app = build_app(AppConfig {
        data,
        settings: settings.clone(),
        sink: Arc::new(strobe_game::analytics::NullEventSink),
        toy: ToySlot::Recorder(toy_events),
        restored,
        restored_save,
        session_id: format!("play-{}", std::process::id()),
        save_path: save_path.clone(),
    });

    let ui = Ui {
        autoplay,
        ..Ui::default()
    };
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "HYPNOSYNC — Strobe (Demo)".to_string(),
                    resolution: (1280, 720).into(),
                    ..default()
                }),
                ..default()
            })
            .set(bevy::asset::AssetPlugin {
                file_path: assets_dir.to_string_lossy().into_owned(),
                ..default()
            }),
    );
    app.insert_non_send(SimHandle {
        app: sim_app,
        accumulator: 0.0,
        save_path,
        settings_path,
        restored_save,
        saved_on_exit: false,
    });
    app.insert_resource(Snap::default());
    app.insert_resource(ui);
    app.insert_resource(PlayData { data: data_ui });
    app.insert_resource(Pending::default());
    app.insert_resource(UiModel::default());
    app.add_systems(Startup, setup);
    app.add_systems(
        Update,
        (
            handle_pointer,
            drive_sim,
            sync_visuals,
            sync_scene_vis,
            living_still,
            on_exit,
        ),
    );
    let exit = app.run();
    println!("strobe-play: exit: {exit:?}");
    if !matches!(exit, AppExit::Success) {
        std::process::exit(1);
    }
}

// ----------------------------------------------------------------
// Tests: the guided loop's hub model (Owner ruling
// 2026-12-12 — the hub carries no standing session entry;
// the loop's current step gates what the hub offers).

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> GameData {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/data");
        GameData::load(&dir).expect("the authored data loads")
    }

    fn hub_snap(clears: i32) -> Snap {
        Snap {
            screen: Screen::Hub,
            consent: true,
            clears,
            ..Snap::default()
        }
    }

    fn game_ui(practice_done: bool, end_card_seen: bool) -> Ui {
        Ui {
            view: View::Game,
            practice_done,
            end_card_seen,
            ..Ui::default()
        }
    }

    fn hub_btns(ui: &Ui, snap: &Snap) -> Vec<Btn> {
        let (btns, _, _) = build_ui(snap, ui, &data());
        btns
    }

    #[test]
    fn hub_before_practice_offers_practice_and_no_session_entry() {
        let ui = game_ui(false, false);
        let btns = hub_btns(&ui, &hub_snap(0));
        assert!(btns.iter().any(|b| b.act == Act::PracticeStart));
        assert!(!btns.iter().any(|b| b.act == Act::RequestSession));
    }

    #[test]
    fn hub_after_practice_offers_session_a() {
        let ui = game_ui(true, false);
        let btns = hub_btns(&ui, &hub_snap(0));
        let entry = btns
            .iter()
            .find(|b| b.id == "session-a")
            .expect("the Session A entry is offered");
        assert!(entry.act == Act::RequestSession);
        assert!(!btns.iter().any(|b| b.act == Act::PracticeStart));
    }

    #[test]
    fn hub_after_session_a_offers_session_b() {
        // Practice state is presentation-side and starts
        // fresh on a restored save; the step is read from
        // the banked clears, so both flag states offer B.
        for practice_done in [false, true] {
            let ui = game_ui(practice_done, false);
            let btns = hub_btns(&ui, &hub_snap(1));
            let entry = btns
                .iter()
                .find(|b| b.id == "session-b")
                .expect("the Session B entry is offered");
            assert!(entry.act == Act::RequestSession);
        }
    }

    #[test]
    fn hub_before_the_card_offers_no_entry_after_session_b() {
        let ui = game_ui(true, false);
        let btns = hub_btns(&ui, &hub_snap(2));
        assert!(!btns.iter().any(|b| b.act == Act::RequestSession));
    }

    #[test]
    fn hub_free_play_after_the_card_offers_a_session_entry() {
        let ui = game_ui(true, true);
        let btns = hub_btns(&ui, &hub_snap(2));
        let entry = btns
            .iter()
            .find(|b| b.id == "session-free")
            .expect("the free-play entry is offered");
        assert!(entry.act == Act::RequestSession);
    }

    #[test]
    fn no_hub_state_offers_a_listen_together_entry() {
        for (practice_done, clears, end_card_seen) in [
            (false, 0, false),
            (true, 0, false),
            (false, 1, false),
            (true, 1, false),
            (true, 2, false),
            (true, 2, true),
            (true, 5, true),
        ] {
            let ui = game_ui(practice_done, end_card_seen);
            let btns = hub_btns(&ui, &hub_snap(clears));
            assert!(
                !btns.iter().any(|b| b.label == "Listen together"),
                "clears={clears} practice_done={practice_done} end_card_seen={end_card_seen}"
            );
        }
    }
}
