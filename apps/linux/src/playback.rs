use adw::prelude::*;
use gst::prelude::*;
use screenroom_client_core::{self as core, PlaybackEventKind as Event};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::dots;
use crate::media::Media;
use crate::playback_state::{Timeline, clock, media_position, session_blocked as blocked};
#[path = "up_next.rs"]
mod up_next;

#[derive(Default)]
pub struct Start {
    pub next_client: Option<Arc<core::Client>>,
    pub beginning: bool,
    pub progress: Option<u8>,
    pub runtime_ms: Option<u64>,
    pub next: Option<Box<dyn Fn(core::Item)>>,
    pub on_saved: Option<Box<dyn Fn()>>,
}

fn periodic_report(ticks: u64, paused: bool, scrubbing: bool) -> Option<Event> {
    if ticks.is_multiple_of(15) {
        Some(Event::Heartbeat)
    } else if ticks.is_multiple_of(10) && !paused && !scrubbing {
        Some(Event::Progress)
    } else {
        None
    }
}

#[test]
fn scrub_retains_heartbeats_without_reporting_preview_positions() {
    for paused in [false, true] {
        let events: Vec<_> = (1..=60)
            .filter_map(|tick| periodic_report(tick, paused, true))
            .collect();
        assert_eq!(events, vec![Event::Heartbeat; 4]);
    }
    assert_eq!(periodic_report(10, false, false), Some(Event::Progress));
    assert_eq!(periodic_report(30, false, false), Some(Event::Heartbeat));
}

const DIAGNOSTIC_MARKERS: &[&str] = &[
    "open.begin",
    "open.end",
    "create.begin",
    "create.end",
    "reply.send.begin",
    "reply.send.end",
    "reply.accept.begin",
    "reply.accept.end",
    "attach.begin",
    "attach.end",
    "attach.uri.begin",
    "attach.uri.end",
    "attach.paused.begin",
    "attach.paused.end",
    "detach.begin",
    "detach.end",
    "detach.null.begin",
    "detach.null.end",
    "query.position.begin",
    "query.position.end",
    "query.duration.begin",
    "query.duration.end",
    "bus.error",
    "bus.eos",
    "bus.async-done",
    "bus.state-changed",
    "bus.playing.begin",
    "bus.playing.end",
    "gtk.heartbeat",
];

fn diagnostics_enabled(flag: Option<&str>, phase: Option<&str>, journey: Option<&str>) -> bool {
    flag == Some("1") && phase == Some("readiness") && journey == Some("playback")
}

fn diagnostic_line(sequence: u32, elapsed_ms: u128, marker: &str) -> Option<String> {
    (sequence > 0 && sequence <= 256 && DIAGNOSTIC_MARKERS.contains(&marker)).then(|| {
        format!("playback-diagnostic sequence={sequence} elapsed_ms={elapsed_ms} marker={marker}")
    })
}

struct Diagnostics {
    start: Instant,
    sequence: std::sync::atomic::AtomicU32,
    heartbeats: std::sync::atomic::AtomicU32,
}

fn diagnostics() -> Option<&'static Diagnostics> {
    static STATE: std::sync::OnceLock<Option<Diagnostics>> = std::sync::OnceLock::new();
    STATE
        .get_or_init(|| {
            diagnostics_enabled(
                std::env::var("SCREENROOM_PLAYBACK_DIAGNOSTICS")
                    .ok()
                    .as_deref(),
                std::env::var("SCREENROOM_E2E_PLAYBACK_PHASE")
                    .ok()
                    .as_deref(),
                std::env::var("SCREENROOM_E2E_JOURNEY").ok().as_deref(),
            )
            .then(|| Diagnostics {
                start: Instant::now(),
                sequence: std::sync::atomic::AtomicU32::new(0),
                heartbeats: std::sync::atomic::AtomicU32::new(0),
            })
        })
        .as_ref()
}

fn diagnostic_event(marker: &'static str) {
    use std::sync::atomic::Ordering::Relaxed;
    if let Some(state) = diagnostics()
        && let Ok(previous) = state
            .sequence
            .fetch_update(Relaxed, Relaxed, |value| (value < 256).then(|| value + 1))
        && let Some(line) = diagnostic_line(previous + 1, state.start.elapsed().as_millis(), marker)
    {
        eprintln!("{line}");
    }
}

struct DiagnosticSpan(&'static str);

fn diagnostic_span(begin: &'static str, end: &'static str) -> DiagnosticSpan {
    diagnostic_event(begin);
    DiagnosticSpan(end)
}

impl Drop for DiagnosticSpan {
    fn drop(&mut self) {
        diagnostic_event(self.0);
    }
}

#[test]
fn playback_diagnostic_contract() {
    assert!(diagnostics_enabled(
        Some("1"),
        Some("readiness"),
        Some("playback")
    ));
    for flag in [None, Some(""), Some("0"), Some("true"), Some("01")] {
        assert!(!diagnostics_enabled(
            flag,
            Some("readiness"),
            Some("playback")
        ));
    }
    assert!(!diagnostics_enabled(
        Some("1"),
        Some("capture"),
        Some("playback")
    ));
    assert!(!diagnostics_enabled(
        Some("1"),
        Some("readiness"),
        Some("browse")
    ));
    for marker in DIAGNOSTIC_MARKERS {
        assert_eq!(
            diagnostic_line(1, 42, marker),
            Some(format!(
                "playback-diagnostic sequence=1 elapsed_ms=42 marker={marker}"
            ))
        );
    }
    for sequence in [0, 257, u32::MAX] {
        assert!(diagnostic_line(sequence, 0, "gtk.heartbeat").is_none());
    }
    assert!(diagnostic_line(1, 0, "https://private.invalid/?cap=secret").is_none());
    assert!(diagnostic_line(1, 0, "session:private").is_none());
}

fn idle_diagnostics_enabled(
    flag: Option<&str>,
    phase: Option<&str>,
    journey: Option<&str>,
) -> bool {
    flag == Some("1") && phase == Some("idle") && journey == Some("playback")
}

fn idle_decision_line(
    sequence: u32,
    elapsed_ms: u128,
    idle_age_ms: u128,
    flags: [bool; 12],
) -> Option<String> {
    (1..=128).contains(&sequence).then(|| {
        let [
            paused,
            busy,
            blocked,
            preroll,
            started,
            menu_visible,
            menu_mapped,
            control_focus,
            keyboard_engaged,
            scrubbing,
            show,
            preparing,
        ] = flags;
        serde_json::json!({
            "sequence":sequence,"elapsed_ms":elapsed_ms,"idle_age_ms":idle_age_ms,
            "paused":paused,"busy":busy,"blocked":blocked,"preroll":preroll,
            "started":started,"menu_visible":menu_visible,"menu_mapped":menu_mapped,
            "control_focus":control_focus,"keyboard_engaged":keyboard_engaged,
            "scrubbing":scrubbing,"show":show,"preparing":preparing
        })
        .to_string()
    })
}

fn idle_sample(sequence: u32, last: Duration, elapsed: Duration) -> Option<(u32, Duration)> {
    if sequence >= 128
        || (sequence > 0 && elapsed.saturating_sub(last) < Duration::from_millis(200))
    {
        None
    } else {
        Some((sequence + 1, elapsed))
    }
}

fn idle_diagnostic_start() -> Option<&'static Instant> {
    static START: std::sync::OnceLock<Option<Instant>> = std::sync::OnceLock::new();
    START
        .get_or_init(|| {
            idle_diagnostics_enabled(
                std::env::var("SCREENROOM_PLAYBACK_DIAGNOSTICS")
                    .ok()
                    .as_deref(),
                std::env::var("SCREENROOM_E2E_PLAYBACK_PHASE")
                    .ok()
                    .as_deref(),
                std::env::var("SCREENROOM_E2E_JOURNEY").ok().as_deref(),
            )
            .then(Instant::now)
        })
        .as_ref()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IdleRevealOrigin {
    Key,
    Motion,
    StagePress,
    ScrubPress,
    ScrubRelease,
    MenuClosed,
}

impl IdleRevealOrigin {
    fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Motion => "motion",
            Self::StagePress => "stage-press",
            Self::ScrubPress => "scrub-press",
            Self::ScrubRelease => "scrub-release",
            Self::MenuClosed => "menu-closed",
        }
    }
}

fn idle_receipt_line(
    sequence: u32,
    elapsed_ms: u128,
    idle_age_ms: u128,
    origin: IdleRevealOrigin,
    coordinates: Option<(f64, f64)>,
    previous: &mut Option<(f64, f64)>,
) -> Option<String> {
    if !(1..=128).contains(&sequence) || elapsed_ms > 128 * 200 {
        return None;
    }
    let motion = origin == IdleRevealOrigin::Motion;
    let current = coordinates.filter(|(x, y)| motion && x.is_finite() && y.is_finite());
    let prior = previous.filter(|(x, y)| motion && x.is_finite() && y.is_finite());
    let delta = current.zip(prior).and_then(|((x, y), (px, py))| {
        let (dx, dy) = (x - px, y - py);
        (dx.is_finite() && dy.is_finite()).then_some((dx, dy))
    });
    let changed = current.zip(prior).map(|(current, prior)| current != prior);
    if let Some(current) = current {
        *previous = Some(current);
    }
    Some(
        serde_json::json!({
            "sequence":sequence, "elapsed_ms":elapsed_ms, "idle_age_before_reveal_ms":idle_age_ms,
            "origin":origin.name(), "coordinate_space":"stage-local",
            "coordinates_valid":motion.then_some(current.is_some()),
            "x":current.map(|p|p.0), "y":current.map(|p|p.1),
            "previous_x":prior.map(|p|p.0), "previous_y":prior.map(|p|p.1),
            "delta_x":delta.map(|p|p.0), "delta_y":delta.map(|p|p.1),
            "coordinates_changed":changed
        })
        .to_string(),
    )
}

fn idle_receipt(origin: IdleRevealOrigin, coordinates: Option<(f64, f64)>, idle_age: Duration) {
    let Some(start) = idle_diagnostic_start() else {
        return;
    };
    static STATE: std::sync::Mutex<(u32, Option<(f64, f64)>)> = std::sync::Mutex::new((0, None));
    let Ok(mut state) = STATE.lock() else { return };
    let sequence = state.0.saturating_add(1);
    if let Some(line) = idle_receipt_line(
        sequence,
        start.elapsed().as_millis(),
        idle_age.as_millis(),
        origin,
        coordinates,
        &mut state.1,
    ) {
        state.0 = sequence;
        eprintln!("playback-idle-receipt {line}");
    }
}

fn idle_chrome_line(
    sequence: u32,
    elapsed_ms: u128,
    requested_show: bool,
    chrome: [bool; 4],
) -> Option<String> {
    if !(1..=128).contains(&sequence) || elapsed_ms > 25600 {
        return None;
    }
    Some(
        serde_json::json!({
            "sequence":sequence, "elapsed_ms":elapsed_ms, "requested_show":requested_show,
            "header_reveal_child":chrome[0], "header_child_revealed":chrome[1],
            "footer_reveal_child":chrome[2], "footer_child_revealed":chrome[3]
        })
        .to_string(),
    )
}

#[test]
fn idle_chrome_contract() {
    for bits in 0..16 {
        let flags = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0];
        let line = idle_chrome_line(1, 200, false, flags).unwrap();
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 7);
        assert_eq!(value["header_reveal_child"], flags[0]);
        assert_eq!(value["header_child_revealed"], flags[1]);
        assert_eq!(value["footer_reveal_child"], flags[2]);
        assert_eq!(value["footer_child_revealed"], flags[3]);
    }
    assert!(idle_chrome_line(0, 0, false, [false; 4]).is_none());
    assert!(idle_chrome_line(129, 0, false, [false; 4]).is_none());
    assert!(idle_chrome_line(1, 25601, false, [false; 4]).is_none());
}

fn idle_decision(idle_age: Duration, flags: [bool; 12], chrome: impl FnOnce() -> [bool; 4]) {
    struct State {
        start: Instant,
        samples: std::sync::Mutex<(u32, Duration)>,
    }
    static STATE: std::sync::OnceLock<Option<State>> = std::sync::OnceLock::new();
    let state = STATE.get_or_init(|| {
        idle_diagnostic_start().map(|start| State {
            start: *start,
            samples: std::sync::Mutex::new((0, Duration::ZERO)),
        })
    });
    let Some(state) = state else { return };
    let Ok(mut samples) = state.samples.lock() else {
        return;
    };
    let elapsed = state.start.elapsed();
    let Some(next) = idle_sample(samples.0, samples.1, elapsed) else {
        return;
    };
    *samples = next;
    if let Some(line) = idle_chrome_line(samples.0, elapsed.as_millis(), flags[10], chrome()) {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(samples.0 > 1)
            .truncate(samples.0 == 1)
            .open("/artifacts/playback-idle-chrome.jsonl")
        {
            let _ = writeln!(file, "{line}");
        }
    }
    if let Some(line) =
        idle_decision_line(samples.0, elapsed.as_millis(), idle_age.as_millis(), flags)
    {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/artifacts/playback-idle-decisions.jsonl")
        {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[test]
fn idle_receipt_emitter_fixture() {
    if std::env::var("SCREENROOM_IDLE_RECEIPT_UNIT")
        .ok()
        .as_deref()
        != Some("1")
    {
        return;
    }
    let origins = [
        IdleRevealOrigin::Key,
        IdleRevealOrigin::Motion,
        IdleRevealOrigin::StagePress,
        IdleRevealOrigin::ScrubPress,
        IdleRevealOrigin::ScrubRelease,
        IdleRevealOrigin::MenuClosed,
    ];
    for index in 0..140 {
        idle_receipt(
            origins[index % origins.len()],
            Some((642.0, 402.0)),
            Duration::from_millis(1000),
        );
    }
}

#[test]
fn idle_receipt_contract() {
    let mut previous = None;
    let mut sample = |sequence, coordinates| -> serde_json::Value {
        serde_json::from_str(
            &idle_receipt_line(
                sequence,
                10,
                900,
                IdleRevealOrigin::Motion,
                coordinates,
                &mut previous,
            )
            .unwrap(),
        )
        .unwrap()
    };
    let first = sample(1, Some((642.0, 402.0)));
    assert!(first["previous_x"].is_null());
    let same = sample(2, Some((642.0, 402.0)));
    assert_eq!(same["coordinates_changed"], false);
    assert_eq!(same["delta_x"], 0.0);
    let small = sample(3, Some((642.0001, 402.0)));
    assert_eq!(small["coordinates_changed"], true);
    assert!(small["delta_x"].as_f64().unwrap() > 0.0);
    for coordinates in [
        None,
        Some((f64::NAN, 0.0)),
        Some((1.0, f64::INFINITY)),
        Some((f64::NEG_INFINITY, 0.0)),
    ] {
        let invalid = sample(4, coordinates);
        assert_eq!(invalid["coordinates_valid"], false);
        for key in ["x", "y", "delta_x", "delta_y", "coordinates_changed"] {
            assert!(invalid[key].is_null());
        }
        assert_eq!(invalid["previous_x"], 642.0001);
    }
    sample(5, Some((f64::MAX, f64::MAX)));
    let overflow = sample(6, Some((-f64::MAX, -f64::MAX)));
    assert!(overflow["delta_x"].is_null() && overflow["delta_y"].is_null());
    for origin in [
        IdleRevealOrigin::Key,
        IdleRevealOrigin::StagePress,
        IdleRevealOrigin::ScrubPress,
        IdleRevealOrigin::ScrubRelease,
        IdleRevealOrigin::MenuClosed,
    ] {
        let old = previous;
        let row: serde_json::Value = serde_json::from_str(
            &idle_receipt_line(7, 10, 900, origin, Some((1.0, 2.0)), &mut previous).unwrap(),
        )
        .unwrap();
        assert_eq!(previous, old);
        assert!(row["x"].is_null() && row["previous_x"].is_null());
        assert!(row["coordinates_valid"].is_null());
        assert_eq!(row["origin"], origin.name());
    }
    for (sequence, elapsed) in [(0, 0), (129, 0), (u32::MAX, 0), (1, 25601)] {
        let old = previous;
        assert!(
            idle_receipt_line(
                sequence,
                elapsed,
                0,
                IdleRevealOrigin::Motion,
                Some((1.0, 2.0)),
                &mut previous
            )
            .is_none()
        );
        assert_eq!(previous, old);
    }
    assert!(
        idle_receipt_line(128, 25600, 0, IdleRevealOrigin::Motion, None, &mut previous).is_some()
    );
    for (flag, phase, journey, expected) in [
        (None, None, None, 0),
        (Some("1"), None, None, 0),
        (Some("0"), Some("idle"), Some("playback"), 0),
        (Some("true"), Some("idle"), Some("playback"), 0),
        (Some("1"), Some("capture"), Some("playback"), 0),
        (Some("1"), Some("idle"), Some("browse"), 0),
        (Some("1"), Some("idle"), Some("playback"), 128),
    ] {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "playback::idle_receipt_emitter_fixture",
                "--nocapture",
            ])
            .env("SCREENROOM_IDLE_RECEIPT_UNIT", "1");
        for (name, value) in [
            ("SCREENROOM_PLAYBACK_DIAGNOSTICS", flag),
            ("SCREENROOM_E2E_PLAYBACK_PHASE", phase),
            ("SCREENROOM_E2E_JOURNEY", journey),
        ] {
            command.env_remove(name);
            if let Some(value) = value {
                command.env(name, value);
            }
        }
        let output = command.output().unwrap();
        assert!(output.status.success());
        let stderr = String::from_utf8(output.stderr).unwrap();
        let receipts: Vec<_> = stderr
            .lines()
            .filter_map(|line| line.strip_prefix("playback-idle-receipt "))
            .collect();
        assert_eq!(receipts.len(), expected);
        for (index, line) in receipts.iter().enumerate() {
            let row: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(row["sequence"], index + 1);
            assert_eq!(row.as_object().unwrap().len(), 13);
            assert_eq!(row["coordinate_space"], "stage-local");
            assert!(
                [
                    "key",
                    "motion",
                    "stage-press",
                    "scrub-press",
                    "scrub-release",
                    "menu-closed"
                ]
                .contains(&row["origin"].as_str().unwrap())
            );
            assert!(row["elapsed_ms"].as_u64().unwrap() <= 25600);
            assert!(!line.contains("http") && !line.contains("NaN") && !line.contains("Infinity"));
        }
        if expected > 0 {
            let names: std::collections::HashSet<_> = receipts
                .iter()
                .map(|line| {
                    serde_json::from_str::<serde_json::Value>(line).unwrap()["origin"]
                        .as_str()
                        .unwrap()
                        .to_owned()
                })
                .collect();
            assert_eq!(names.len(), 6);
        }
    }
}

#[test]
fn idle_diagnostic_contract() {
    let mut samples = (0, Duration::ZERO);
    for index in 0..128 {
        samples = idle_sample(samples.0, samples.1, Duration::from_millis(index * 200)).unwrap();
        assert_eq!(samples.0 as u64, index + 1);
        assert!(
            idle_sample(samples.0, samples.1, samples.1 + Duration::from_millis(199)).is_none()
        );
    }
    assert!(idle_sample(samples.0, samples.1, Duration::from_secs(100)).is_none());
    for flag in [None, Some(""), Some("0"), Some("1"), Some("true")] {
        for phase in [
            None,
            Some("capture"),
            Some("readiness"),
            Some("motion"),
            Some("idle"),
        ] {
            for journey in [None, Some("browse"), Some("playback")] {
                assert_eq!(
                    idle_diagnostics_enabled(flag, phase, journey),
                    flag == Some("1") && phase == Some("idle") && journey == Some("playback")
                );
            }
        }
    }
    for sequence in [0, 129, u32::MAX] {
        assert!(idle_decision_line(sequence, 0, 0, [false; 12]).is_none());
    }
    for bit in 0..12 {
        let mut flags = [false; 12];
        flags[bit] = true;
        let line = idle_decision_line(128, 200, 3000, flags).unwrap();
        let row: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(row.as_object().unwrap().len(), 15);
        assert_eq!(
            row.as_object()
                .unwrap()
                .values()
                .filter(|v| **v == true)
                .count(),
            1
        );
        assert!(!line.contains("http"));
        assert_eq!(row["idle_age_ms"], 3000);
    }
}

#[derive(Default)]
struct MotionActivity(Cell<Option<(f64, f64)>>);

impl MotionActivity {
    fn moved(&self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() || self.0.get() == Some((x, y)) {
            return false;
        }
        self.0.set(Some((x, y)));
        true
    }

    fn left(&self) {
        self.0.set(None);
    }
}

#[test]
fn motion_activity_contract() {
    let activity = MotionActivity::default();
    let receipts = [
        (3542, 548.0, 372.0, 590),
        (3562, 552.0, 376.0, 19),
        (3952, 552.0, 376.0, 390),
        (4961, 552.0, 376.0, 1008),
        (5983, 552.0, 376.0, 1022),
        (6961, 552.0, 376.0, 977),
        (7967, 552.0, 376.0, 1006),
        (8964, 552.0, 376.0, 996),
        (9958, 552.0, 376.0, 993),
        (10985, 552.0, 376.0, 1027),
        (11960, 552.0, 376.0, 974),
        (12964, 552.0, 376.0, 1004),
        (13965, 552.0, 376.0, 1001),
    ];
    let mut last_activity = 0;
    for (index, (elapsed, x, y, _old_age)) in receipts.into_iter().enumerate() {
        let changed = activity.moved(x, y);
        assert_eq!(changed, index < 2);
        if changed {
            last_activity = elapsed;
        }
        assert_eq!(
            screenroom_linux::player_presentation::Visibility::default()
                .show(Duration::from_millis(elapsed - last_activity)),
            elapsed < 6562,
        );
    }
    assert_eq!(last_activity, 3562);
    assert!(activity.moved(552.000001, 376.0));
    assert!(activity.moved(552.000001, 376.000001));
    assert!(!activity.moved(552.000001, 376.000001));
    for (x, y) in [
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
        (f64::NEG_INFINITY, 1.0),
    ] {
        let old = activity.0.get();
        assert!(!activity.moved(x, y));
        assert_eq!(activity.0.get(), old);
    }
    assert!(!activity.moved(552.000001, 376.000001));
    activity.left();
    assert!(activity.moved(552.000001, 376.000001));
    assert!(!activity.moved(552.000001, 376.000001));
    let other_player = MotionActivity::default();
    assert!(other_player.moved(552.000001, 376.000001));
    assert!(!activity.moved(552.000001, 376.000001));
    other_player.left();
    assert!(!activity.moved(552.000001, 376.000001));
    let first_invalid = MotionActivity::default();
    assert!(!first_invalid.moved(f64::NAN, 0.0));
    assert!(first_invalid.moved(0.0, 0.0));
    assert!(!first_invalid.moved(-0.0, 0.0));
}

#[derive(Clone)]
struct Observation {
    position: u64,
    paused: bool,
    muted: bool,
    volume: f64,
}

/// One change to what is playing.
#[derive(Default)]
struct Change {
    choices: Option<core::PlaybackTrackChoices>,
    /// Ask for the widely playable conversion after the original failed.
    fallback: bool,
    quality: Option<core::PlaybackQuality>,
}

enum Command {
    Create,
    Check,
    Update(Change, Observation),
    RetryUpdate,
    Report(Event, Observation),
    Stop(Option<u64>, String),
}

#[derive(Default)]
struct ReportQueue {
    active: Cell<bool>,
    deferred: RefCell<Option<Command>>,
}

impl ReportQueue {
    fn submit(&self, command: Command) -> Option<Command> {
        if self.active.get() {
            // Only unsent observations can be coalesced. Transport changes take priority.
            if matches!(command, Command::Update(..) | Command::Report(..))
                && !matches!(*self.deferred.borrow(), Some(Command::Update(..)))
            {
                self.deferred.replace(Some(command));
            }
            return None;
        }
        self.active.set(matches!(command, Command::Report(..)));
        Some(command)
    }

    fn finish(&self, usable: bool) -> Option<Command> {
        self.active.set(false);
        self.deferred.take().filter(|_| usable)
    }
}

#[test]
fn lagging_start_coalesces_unsent_controls_and_discards_them_on_failure_or_close() {
    let queue = ReportQueue::default();
    let observation = Observation {
        position: 500,
        paused: false,
        muted: false,
        volume: 1.0,
    };
    for usable in [true, false] {
        assert!(
            queue
                .submit(Command::Report(Event::Started, observation.clone()))
                .is_some()
        );
        assert!(
            queue
                .submit(Command::Report(
                    Event::Paused,
                    Observation {
                        paused: true,
                        ..observation.clone()
                    }
                ))
                .is_none()
        );
        assert!(
            queue
                .submit(Command::Report(Event::Resumed, observation.clone()))
                .is_none()
        );
        assert_eq!(
            matches!(
                queue.finish(usable),
                Some(Command::Report(Event::Resumed, _))
            ),
            usable
        );
        assert!(!queue.active.get());
        assert!(queue.finish(true).is_none());
    }
    assert!(
        queue
            .submit(Command::Report(Event::Progress, observation.clone()))
            .is_some()
    );
    assert!(
        queue
            .submit(Command::Report(Event::Seeked, observation.clone()))
            .is_none()
    );
    assert!(
        queue
            .submit(Command::Update(
                Change {
                    fallback: true,
                    ..Default::default()
                },
                observation
            ))
            .is_none()
    );
    assert!(matches!(
        queue.finish(true),
        Some(Command::Update(Change { fallback: true, .. }, _))
    ));
}

struct Reply {
    session: Option<core::PlaybackSession>,
    message: &'static str,
    blocked: bool,
    retry_create: bool,
    retry_update: bool,
    stop_confirmed: Option<bool>,
    can_update: bool,
}

fn stop_saved(session: &core::PlaybackSession, sequence: u32) -> bool {
    session.state == core::PlaybackState::Stopped
        && session.last_accepted_sequence == sequence
        && session.pending_operation.is_none()
        && session.failure_code.is_none()
        && !session.cleanup_pending
        && session.report_outcome == core::PlaybackReportOutcome::Confirmed
}

fn local_stop(session: &core::PlaybackSession, sequence: u32) -> bool {
    session.state == core::PlaybackState::Stopped
        && session.last_accepted_sequence == sequence
        && session.pending_operation.is_none()
        && session.failure_code.is_none()
        && session.report_outcome == core::PlaybackReportOutcome::NotSent
}

#[test]
fn releasing_the_session_does_not_confirm_watch_history() {
    let mut stopped = core::PlaybackSession {
        state: core::PlaybackState::Stopped,
        last_accepted_sequence: 4,
        report_outcome: core::PlaybackReportOutcome::NotSent,
        ..Default::default()
    };
    assert!(!stop_saved(&stopped, 4));
    stopped.cleanup_pending = true;
    assert!(local_stop(&stopped, 4));
    assert!(!local_stop(&stopped, 5));
    stopped.cleanup_pending = false;
    stopped.report_outcome = core::PlaybackReportOutcome::Confirmed;
    assert!(!stop_saved(&stopped, 5));
    assert!(stop_saved(&stopped, 4));
    stopped.cleanup_pending = true;
    assert!(!stop_saved(&stopped, 4));
}

fn exit_position(position: Option<u64>, session: &core::PlaybackSession) -> Option<u64> {
    position.or_else(|| {
        crate::playback_state::milliseconds(&session.transport.as_ref()?.start_position_ms)
    })
}

#[test]
fn closing_before_create_returns_preserves_resume_and_explicit_zero() {
    let mut session = core::PlaybackSession::default();
    assert_eq!(exit_position(None, &session), None);
    session.transport = Some(core::PlaybackTransport {
        start_position_ms: "90200".into(),
        ..Default::default()
    });
    assert_eq!(exit_position(None, &session), Some(90200));
    assert_eq!(exit_position(Some(0), &session), Some(0));
}

fn stop_request(
    session: &core::PlaybackSession,
    position: u64,
    reason: String,
    sequence: u32,
) -> core::StopPlaybackSessionRequest {
    core::StopPlaybackSessionRequest {
        session_id: session.session_id.clone(),
        control_capability: session.control_capability.clone(),
        request_id: uuid::Uuid::new_v4().to_string(),
        final_sequence: sequence,
        transport_revision: session.transport_revision,
        position_ms: position.to_string(),
        stop_reason: reason,
    }
}

async fn read(
    client: &Arc<core::Client>,
    session: &core::PlaybackSession,
) -> Result<Option<core::PlaybackSession>, core::ClientError> {
    Ok(client
        .clone()
        .get_playback_session(core::GetPlaybackSessionRequest {
            session_id: session.session_id.clone(),
            control_capability: session.control_capability.clone(),
        })
        .await?
        .session)
}

fn creation_failure_message(error: &core::ClientError) -> &'static str {
    match error {
        core::ClientError::Playback { code } => crate::playback_state::failure_message(code),
        _ if missing_playback_user(error) => {
            "Screenroom has no user configured for playback. Ask your server administrator for setup help."
        }
        _ => "Couldn’t start playback. Open playback settings to retry.",
    }
}

fn update_failure_message(error: &core::ClientError, uncertain: &'static str) -> &'static str {
    match error {
        core::ClientError::Playback { code } => crate::playback_state::failure_message(code),
        _ => uncertain,
    }
}

#[test]
fn capacity_is_distinct_from_an_uncertain_update() {
    let error = core::ClientError::Playback {
        code: core::PlaybackErrorCode::CapacityExhausted,
    };
    let capacity = "Too many videos are playing. Close the player and try later.";
    assert_eq!(creation_failure_message(&error), capacity);
    assert_eq!(update_failure_message(&error, "Check playback."), capacity);
    assert_eq!(
        update_failure_message(&core::ClientError::PlaybackUncertain, "Check playback."),
        "Check playback."
    );
}

fn missing_playback_user(error: &core::ClientError) -> bool {
    matches!(error, core::ClientError::InvalidArgument { reason } if reason == "requires an explicit local user_id")
}

fn classify_media_error(error: &gtk::glib::Error) -> core::NativePlaybackFailure {
    use core::NativePlaybackFailure as Failure;
    if error.matches(gst::CoreError::MissingPlugin)
        || error.matches(gst::StreamError::CodecNotFound)
    {
        Failure::MissingComponent
    } else if let Some(kind) = error.kind::<gst::StreamError>() {
        match kind {
            gst::StreamError::Decode | gst::StreamError::Demux | gst::StreamError::Format => {
                Failure::Decode
            }
            _ => Failure::Pipeline,
        }
    } else if let Some(kind) = error.kind::<gst::ResourceError>() {
        match kind {
            gst::ResourceError::OpenRead
            | gst::ResourceError::Read
            | gst::ResourceError::NotFound
            | gst::ResourceError::NotAuthorized => Failure::MediaRead,
            _ => Failure::Pipeline,
        }
    } else {
        Failure::Pipeline
    }
}

fn reconnectable(error: &gtk::glib::Error) -> bool {
    matches!(
        error.kind::<gst::ResourceError>(),
        Some(gst::ResourceError::Read | gst::ResourceError::OpenRead)
    )
}

#[test]
fn only_read_interruptions_trigger_pipeline_reconnects() {
    for (code, expected) in [
        (gst::ResourceError::Read, true),
        (gst::ResourceError::OpenRead, true),
        (gst::ResourceError::NotAuthorized, false),
        (gst::ResourceError::NotFound, false),
    ] {
        assert_eq!(
            reconnectable(&gtk::glib::Error::new(code, "fixture")),
            expected
        );
    }
}

#[test]
fn native_playback_classifies_errors_without_using_message_text() {
    use core::NativePlaybackFailure as Failure;
    let message = "private media URL and application detail";
    assert_eq!(
        classify_media_error(&gtk::glib::Error::new(
            gst::StreamError::CodecNotFound,
            message
        )),
        Failure::MissingComponent
    );
    assert_eq!(
        classify_media_error(&gtk::glib::Error::new(gst::StreamError::Decode, message)),
        Failure::Decode
    );
    assert_eq!(
        classify_media_error(&gtk::glib::Error::new(
            gst::ResourceError::OpenRead,
            message
        )),
        Failure::MediaRead
    );
    assert_eq!(
        classify_media_error(&gtk::glib::Error::new(gst::CoreError::Failed, message)),
        Failure::Pipeline
    );
}

#[test]
fn creation_failure_preserves_typed_help_and_falls_back_to_retry() {
    assert_eq!(
        creation_failure_message(&core::ClientError::Playback {
            code: core::PlaybackErrorCode::ProfileRequired,
        }),
        "Open Settings and link a Jellyfin profile to play this title."
    );
    for error in [
        core::ClientError::PlaybackUncertain,
        core::ClientError::Unavailable {
            reason: "internal service error".into(),
        },
    ] {
        assert_eq!(
            creation_failure_message(&error),
            "Couldn’t start playback. Open playback settings to retry."
        );
    }
}

// This actor owns authority and exact mutation bodies; GTK receives owned snapshots only.
async fn control(
    client: Arc<core::Client>,
    creation: core::CreatePlaybackSessionRequest,
    mut commands: tokio::sync::mpsc::Receiver<Command>,
    replies: tokio::sync::mpsc::Sender<Reply>,
) {
    let mut session: Option<core::PlaybackSession> = None;
    let mut update: Option<core::UpdatePlaybackSessionRequest> = None;
    let mut stopped = false;
    let mut reports = crate::playback_state::Reports::default();
    let mut fallback_used = false;
    while let Some(command) = commands.recv().await {
        let mut message = "";
        let mut failed = false;
        let mut retry_create = false;
        let mut retry_update = false;
        match command {
            Command::Create if session.is_none() && !stopped => {
                let _diagnostic = diagnostic_span("create.begin", "create.end");
                match client
                    .clone()
                    .create_playback_session(creation.clone())
                    .await
                {
                    Ok(response) => session = response.session,
                    Err(error) => {
                        let missing_user = missing_playback_user(&error);
                        core::record_native_playback_failure(
                            core::NativePlaybackStage::CreateSession,
                            if missing_user {
                                core::NativePlaybackFailure::MissingLocalUser
                            } else {
                                core::NativePlaybackFailure::SessionRequest
                            },
                        );
                        failed = true;
                        retry_create = !missing_user;
                        message = creation_failure_message(&error);
                    }
                }
            }
            Command::Check if !stopped => {
                if let Some(current) = &session {
                    match read(&client, current).await {
                        Ok(Some(value)) => {
                            if update.as_ref().is_some_and(|body| {
                                value.transport_revision > body.expected_transport_revision
                            }) {
                                update = None;
                            }
                            session = Some(value);
                        }
                        _ => {
                            failed = true;
                            message = "Couldn’t check playback. Close the player and try again.";
                        }
                    }
                }
                retry_update = update.is_some()
                    && !reports.uncertain()
                    && session.as_ref().is_some_and(|s| !blocked(s));
            }
            Command::Update(change, observation)
                if !stopped
                    && !reports.uncertain()
                    && session.as_ref().is_some_and(|s| !blocked(s))
                    && update.is_none()
                    && (!change.fallback || !fallback_used) =>
            {
                let current = session.as_ref().unwrap();
                fallback_used |= change.fallback;
                update = Some(crate::playback_state::transport_update(
                    current,
                    uuid::Uuid::new_v4().to_string(),
                    observation.position,
                    change.choices,
                    change.fallback,
                    change.quality,
                ));
                match client
                    .clone()
                    .update_playback_session(update.clone().unwrap())
                    .await
                {
                    Ok(response) => {
                        session = response.session;
                        update = None;
                    }
                    Err(error) => {
                        failed = true;
                        message = update_failure_message(
                            &error,
                            "Couldn’t confirm the playback change. Check playback in settings before retrying.",
                        );
                    }
                }
            }
            Command::RetryUpdate
                if !stopped
                    && !reports.uncertain()
                    && session.as_ref().is_some_and(|s| !blocked(s)) =>
            {
                if let Some(body) = &update {
                    match client.clone().update_playback_session(body.clone()).await {
                        Ok(response) => {
                            session = response.session;
                            update = None;
                        }
                        Err(error) => {
                            failed = true;
                            message = update_failure_message(
                                &error,
                                "Couldn’t confirm the retry. Check playback in settings or close the player.",
                            );
                        }
                    }
                }
            }
            Command::Report(kind, observation)
                if !stopped
                    && !reports.uncertain()
                    && update.is_none()
                    && session.as_ref().is_some_and(|s| !blocked(s)) =>
            {
                let current = session.as_ref().unwrap();
                let Some(sequence) =
                    reports.next(kind == Event::Started, current.last_accepted_sequence)
                else {
                    reports.fail();
                    let _ = replies
                        .send(Reply {
                            session: session.clone(),
                            message: "Couldn’t save your progress. Close the player.",
                            blocked: true,
                            retry_create: false,
                            retry_update: false,
                            stop_confirmed: None,
                            can_update: false,
                        })
                        .await;
                    continue;
                };
                let result = client
                    .clone()
                    .report_playback_event(core::ReportPlaybackEventRequest {
                        session_id: current.session_id.clone(),
                        control_capability: current.control_capability.clone(),
                        transport_revision: current.transport_revision,
                        sequence,
                        kind,
                        position_ms: observation.position.to_string(),
                        paused: observation.paused,
                        muted: observation.muted,
                        volume: observation.volume,
                    })
                    .await;
                match result {
                    Ok(response)
                        if crate::playback_state::accepted_report(
                            current,
                            sequence,
                            observation.paused,
                            &response,
                        ) =>
                    {
                        session = response.session;
                        if response.report_outcome == core::PlaybackReportOutcome::Confirmed {
                            client.invalidate_reads();
                        }
                    }
                    Ok(response) => {
                        reports.fail();
                        if let Some(code) = response.session.and_then(|s| s.failure_code) {
                            failed = true;
                            message = crate::playback_state::failure_message(&code);
                        }
                    }
                    Err(_) => {
                        reports.fail();
                        failed = true;
                        message = "Playback stopped. Your progress may not have been saved.";
                        if let Ok(Some(value)) = read(&client, current).await {
                            session = Some(value);
                        }
                    }
                }
            }
            Command::Stop(position, reason) => {
                if (update.is_some() || reports.uncertain())
                    && let Some(current) = &session
                    && let Ok(Some(value)) = read(&client, current).await
                {
                    session = Some(value);
                }
                let mut message = "Playback stopped. Your progress may not have been saved.";
                let mut released = false;
                if let Some(current) = &session
                    && let Some(position) = exit_position(position, current)
                {
                    let body = stop_request(
                        current,
                        position,
                        reason,
                        reports.final_sequence(current.last_accepted_sequence),
                    );
                    let final_sequence = body.final_sequence;
                    match client.clone().stop_playback_session(body).await {
                        Ok(response) => {
                            if response
                                .session
                                .as_ref()
                                .is_some_and(|s| stop_saved(s, final_sequence))
                            {
                                message = "Playback stopped. Your progress was saved.";
                                released = true;
                            } else if response.session.as_ref().is_some_and(|s| {
                                local_stop(s, final_sequence)
                                    && s.transport_revision == current.transport_revision
                            }) {
                                message =
                                    "Playback stopped. Watch history sync runs in the background.";
                                released = true;
                            }
                        }
                        Err(_) => {
                            // An ambiguous final personal report is never replayed.
                            let _ = read(&client, current).await;
                        }
                    }
                }
                client.invalidate_reads();
                let _ = replies
                    .send(Reply {
                        session: None,
                        message,
                        blocked: true,
                        retry_create: false,
                        retry_update: false,
                        stop_confirmed: Some(released),
                        can_update: false,
                    })
                    .await;
                stopped = true;
            }
            _ => {}
        }
        if stopped {
            break;
        }
        let denied = failed
            || reports.uncertain()
            || update.is_some()
            || session.as_ref().is_none_or(blocked);
        if denied && !failed && message.is_empty() {
            message = "Playback can’t continue. Check playback in settings or close the player.";
        }
        if reports.uncertain() && !failed {
            message = "Playback stopped. Your progress may not have been saved.";
        }
        if update.is_some() && retry_update {
            message = "Playback is stopped. Retry the change in settings or close the player.";
        }
        if denied
            && !failed
            && let Some(code) = session.as_ref().and_then(|s| s.failure_code.as_ref())
        {
            message = crate::playback_state::failure_message(code);
        }
        let _diagnostic = diagnostic_span("reply.send.begin", "reply.send.end");
        let _ = replies
            .send(Reply {
                session: session.clone(),
                message,
                blocked: denied,
                retry_create,
                retry_update,
                stop_confirmed: None,
                can_update: !failed
                    && !reports.uncertain()
                    && update.is_none()
                    && session.as_ref().is_some_and(|s| !blocked(s)),
            })
            .await;
    }
}

fn chrome_description(revealers: [bool; 4]) -> &'static str {
    if revealers.iter().all(|state| !state) {
        "Playback controls hidden"
    } else if revealers.iter().all(|state| *state) {
        "Playback controls visible"
    } else {
        "Playback controls changing"
    }
}

#[test]
fn chrome_description_contract() {
    for bits in 0..16 {
        let flags = std::array::from_fn(|index| bits & (1 << index) != 0);
        assert_eq!(
            chrome_description(flags),
            match bits {
                0 => "Playback controls hidden",
                15 => "Playback controls visible",
                _ => "Playback controls changing",
            }
        );
    }
}

pub struct Player {
    item_id: String,
    item_title: String,
    window: gtk::glib::WeakRef<gtk::Window>,
    display_hold: RefCell<Option<(gtk::Application, u32)>>,
    window_signals: RefCell<Vec<gtk::glib::SignalHandlerId>>,
    previous_focus: Option<gtk::glib::WeakRef<gtk::Widget>>,
    was_fullscreen: bool,
    previous_title: Option<gtk::glib::GString>,
    media: RefCell<Rc<Media>>,
    startup: Instant,
    status: gtk::Label,
    elapsed: dots::Digits,
    time: gtk::Label,
    notes: gtk::Box,
    numbers: gtk::Label,
    seek: gtk::Scale,
    tracks: gtk::Box,
    retry_create: gtk::Button,
    retry_update: gtk::Button,
    fallback: gtk::Button,
    play: gtk::Button,
    skips: [gtk::Button; 2],
    stage: gtk::Overlay,
    header: gtk::Revealer,
    footer: gtk::Revealer,
    menu: gtk::Popover,
    activity: gtk::Box,
    feedback_icon: dots::Icon,
    feedback: gtk::Box,
    check: gtk::Button,
    fullscreen: gtk::Button,
    subtitles: gtk::Button,
    inline_volume: gtk::Scale,
    last_activity: Cell<Instant>,
    motion_activity: MotionActivity,
    accessible_chrome: Cell<Option<&'static str>>,
    scrubbing: Cell<bool>,
    scrub: Cell<crate::playback_state::Scrub>,
    cancelling_seek: Cell<bool>,
    resume_after_seek: Cell<bool>,
    presentation_timer: RefCell<Option<gtk::glib::SourceId>>,
    tick_timer: RefCell<Option<gtk::glib::SourceId>>,
    commands: tokio::sync::mpsc::Sender<Command>,
    session: RefCell<Option<core::PlaybackSession>>,
    timeline: RefCell<Timeline>,
    revision: Cell<u32>,
    attached: Cell<bool>,
    busy: Cell<bool>,
    reports: ReportQueue,
    denied: Cell<bool>,
    allow_update: Cell<bool>,
    closed: Cell<bool>,
    started: Cell<bool>,
    first_frame: Cell<bool>,
    playing_state: Cell<bool>,
    paused: Cell<bool>,
    seeking: Cell<bool>,
    /// A jump asked for while another step was still under way.
    jump: Cell<Option<f64>>,
    preroll: Cell<bool>,
    initial_seek: Cell<bool>,
    fallback_used: Cell<bool>,
    /// The original failed and the server's conversion has not been asked for yet.
    recovering: Cell<bool>,
    reloaded: Cell<bool>,
    failed_during_report: Cell<bool>,
    /// Waiting for the network with playback held.
    buffering: Cell<bool>,
    last_frame: Cell<u64>,
    timing: VideoTiming,
    quality: RefCell<core::PlaybackQuality>,
    /// Audio switched inside the original file, unknown to the server until the next change.
    local_audio: RefCell<Option<String>>,
    entered_fullscreen: Cell<bool>,
    was_active: Cell<bool>,
    ticks: Cell<u64>,
    watch: RefCell<Option<gst::bus::BusWatchGuard>>,
    on_close: Box<dyn Fn(&str)>,
    next: Option<up_next::Next>,
}

fn centered_zoom(width: i32, height: i32, tenths: i32) -> (i32, i32, i32, i32) {
    let w = (width * tenths + 5) / 10;
    let h = (height * tenths + 5) / 10;
    ((width - w) / 2, (height - h) / 2, w, h)
}

#[test]
fn zoom_keeps_center_and_aspect_and_resets() {
    assert_eq!(centered_zoom(1920, 1080, 10), (0, 0, 1920, 1080));
    for n in 11..=15 {
        let (x, y, w, h) = centered_zoom(1920, 1080, n);
        assert_eq!((2 * x + w, 2 * y + h), (1920, 1080));
        assert_eq!(w * 9, h * 16);
        assert_eq!(w, 192 * n);
    }
}

fn video_size(video: &gtk::GraphicsOffload) -> (gtk::Overlay, gtk::Box) {
    let viewport = gtk::Overlay::new();
    viewport.set_hexpand(true);
    viewport.set_vexpand(true);
    viewport.set_overflow(gtk::Overflow::Hidden);
    viewport.set_child(Some(&gtk::DrawingArea::new()));
    viewport.add_overlay(video);
    viewport.set_clip_overlay(video, true);
    let zoom = Rc::new(Cell::new(10));
    let scale = zoom.clone();
    viewport.connect_get_child_position(move |area, _| {
        let (x, y, w, h) = centered_zoom(area.width(), area.height(), scale.get());
        Some(gtk::gdk::Rectangle::new(x, y, w, h))
    });
    let choices = crate::home::column(4);
    choices.append(&crate::home::label("Video size", "muted"));
    let mut group = None;
    for (name, n) in [
        ("Fit", 10),
        ("Fill", 10),
        ("Zoom 1.1×", 11),
        ("Zoom 1.2×", 12),
        ("Zoom 1.3×", 13),
        ("Zoom 1.4×", 14),
        ("Zoom 1.5×", 15),
    ] {
        let button = gtk::CheckButton::with_label(name);
        button.set_group(group.as_ref());
        if group.is_none() {
            button.set_active(true);
            group = Some(button.clone());
        }
        let video = video.downgrade();
        let zoom = zoom.clone();
        button.connect_toggled(move |button| {
            if !button.is_active() {
                return;
            }
            let Some(video) = video.upgrade() else { return };
            if let Some(picture) = video.child().and_downcast::<gtk::Picture>() {
                picture.set_content_fit(if name == "Fill" {
                    gtk::ContentFit::Cover
                } else {
                    gtk::ContentFit::Contain
                });
            }
            zoom.set(n);
            if let Some(viewport) = video.parent() {
                viewport.queue_allocate();
            }
        });
        choices.append(&button);
    }
    (viewport, choices)
}

impl Player {
    pub fn activity(&self) -> Option<core::DeviceAction> {
        if !self.ready() {
            return None;
        }
        let session_id = self.session.borrow().as_ref()?.session_id.clone();
        let timeline = self.timeline.borrow();
        Some(core::DeviceAction {
            session_id,
            item_id: self.item_id.clone(),
            title: self.item_title.clone(),
            state: if self.paused.get() {
                "paused"
            } else {
                "playing"
            }
            .into(),
            position_ms: timeline.position.min(u32::MAX.into()) as u32,
            duration_ms: timeline.duration.unwrap_or_default().min(u32::MAX.into()) as u32,
            ..Default::default()
        })
    }
    pub fn session_matches(&self, session_id: &str) -> bool {
        !session_id.is_empty()
            && !self.closed.get()
            && !self.denied.get()
            && self
                .session
                .borrow()
                .as_ref()
                .is_some_and(|s| s.session_id == session_id)
    }
    pub fn remote(&self, action: &core::DeviceAction) -> bool {
        if !self.session_matches(&action.session_id) {
            return false;
        }
        if action.operation == "stop" {
            self.close("player_exit");
            return true;
        }
        if !self.can_pause() || self.scrubbing.get() {
            return false;
        }
        match action.operation.as_str() {
            "pause" | "resume" => {
                let paused = action.operation == "pause";
                if self.paused.get() != paused {
                    self.play.emit_clicked();
                }
                self.paused.get() == paused && self.session_matches(&action.session_id)
            }
            "seek" if self.ready() => {
                self.seek_to(action.position_ms.into());
                true
            }
            _ => false,
        }
    }
}
fn transport_ready(attached: bool, started: bool, preroll: bool, frames: u64) -> bool {
    attached && started && !preroll && frames > 0
}
#[test]
fn transport_input_requires_a_picture_from_the_current_stream() {
    assert!(!transport_ready(false, true, false, 42));
    assert!(!transport_ready(true, false, false, 1));
    assert!(!transport_ready(true, true, true, 1));
    assert!(!transport_ready(true, true, false, 0));
    assert!(transport_ready(true, true, false, 1));
}

fn pipeline_state(paused: bool, buffering: bool) -> gst::State {
    if paused || buffering {
        gst::State::Paused
    } else {
        gst::State::Playing
    }
}

fn toggle_pause(paused: &Cell<bool>, preroll: bool, buffering: bool) -> Option<gst::State> {
    paused.set(!paused.get());
    // Preroll already holds the pipeline paused. AsyncDone applies the latest intent.
    (!preroll).then(|| pipeline_state(paused.get(), buffering))
}

#[test]
fn pause_during_reconnect_survives_late_playing_report_and_preroll_completion() {
    let queue = ReportQueue::default();
    let paused = Cell::new(false);
    let mut observation = Observation {
        position: 500,
        paused: false,
        muted: false,
        volume: 1.0,
    };
    assert!(
        queue
            .submit(Command::Report(Event::Progress, observation.clone()))
            .is_some()
    );
    assert_eq!(toggle_pause(&paused, true, false), None);
    observation.paused = paused.get();
    assert!(
        queue
            .submit(Command::Report(Event::Paused, observation))
            .is_none()
    );
    assert!(matches!(
        queue.finish(true),
        Some(Command::Report(
            Event::Paused,
            Observation { paused: true, .. }
        ))
    ));
    assert_eq!(pipeline_state(paused.get(), false), gst::State::Paused);
    assert_eq!(
        toggle_pause(&paused, false, false),
        Some(gst::State::Playing)
    );
}

fn icon_button(icon: &str, label: &str) -> gtk::Button {
    let size = match icon {
        "pause" => 42,
        "backward" | "forward" => 39,
        _ => 30,
    };
    let button = gtk::Button::new();
    button.set_child(Some(&dots::Icon::new(icon, size)));
    button.add_css_class("player-icon");
    name_control(&button, label);
    button
}

fn seek_meter(seek: &gtk::Scale) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(seek));
    overlay.set_hexpand(true);
    let stamp = gtk::Label::builder()
        .css_classes(["seek-stamp"])
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .can_target(false)
        .visible(false)
        .build();
    overlay.add_overlay(&stamp);
    let at = Rc::new(Cell::new(0.0));
    let position = at.clone();
    overlay.connect_get_child_position(move |overlay, child| {
        let width = child.measure(gtk::Orientation::Horizontal, -1).1;
        let height = child.measure(gtk::Orientation::Vertical, width).1;
        let x = ((position.get() * f64::from(overlay.width())) as i32 - width / 2)
            .clamp(0, (overlay.width() - width).max(0));
        Some(gtk::gdk::Rectangle::new(x, -height, width, height))
    });
    let hover = gtk::EventControllerMotion::new();
    let show = move |scale: &gtk::Scale, stamp: &gtk::Label, fraction: f64| {
        let t = fraction.clamp(0., 1.);
        stamp.set_text(&clock((t * scale.adjustment().upper()) as u64));
        at.set(t);
        if let Some(parent) = stamp.parent() {
            parent.queue_allocate()
        }
        stamp.set_visible(scale.is_sensitive());
    };
    let weak = seek.downgrade();
    let tip = stamp.clone();
    let motion = show.clone();
    hover.connect_motion(move |_, x, _| {
        if let Some(scale) = weak.upgrade() {
            motion(
                &scale,
                &tip,
                (x - 14.) / f64::from((scale.width() - 28).max(1)),
            );
        }
    });
    let tip = stamp.clone();
    hover.connect_leave(move |_| tip.set_visible(false));
    seek.add_controller(hover);
    let tip = stamp.clone();
    let focus = show.clone();
    seek.connect_has_focus_notify(move |scale| {
        if scale.has_focus() {
            focus(
                scale,
                &tip,
                scale.value() / scale.adjustment().upper().max(1.),
            );
        } else {
            tip.set_visible(false)
        }
    });
    seek.connect_change_value(move |scale, _, value| {
        show(scale, &stamp, value / scale.adjustment().upper().max(1.));
        gtk::glib::Propagation::Proceed
    });
    overlay
}

fn menu_button(label: &str) -> gtk::Button {
    let button = gtk::Button::with_label(label.strip_suffix(" · selected").unwrap_or(label));
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    if let Some(label) = button.child().and_downcast::<gtk::Label>() {
        label.set_wrap(true);
        label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        label.set_max_width_chars(28);
        label.set_xalign(0.0);
    }
    button
}

fn name_control(widget: &impl IsA<gtk::Widget>, name: &str) {
    widget.set_tooltip_text(Some(name));
    widget
        .as_ref()
        .update_property(&[gtk::accessible::Property::Label(name)]);
}

fn chrome(child: &impl IsA<gtk::Widget>, align: gtk::Align) -> gtk::Revealer {
    gtk::Revealer::builder()
        .child(child)
        .valign(align)
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(220)
        .reveal_child(true)
        .build()
}

thread_local! {
    /// The person's choice lasts until the app closes.
    static QUALITY: RefCell<core::PlaybackQuality> =
        const { RefCell::new(core::PlaybackQuality::Auto) };
}

pub fn set_quality(quality: core::PlaybackQuality) {
    QUALITY.set(quality);
}

pub fn quality() -> core::PlaybackQuality {
    QUALITY.with_borrow(Clone::clone)
}

pub fn quality_name(quality: &core::PlaybackQuality) -> &'static str {
    use core::PlaybackQuality as Quality;
    match quality {
        Quality::Original => "Original",
        Quality::UltraHd => "4K",
        Quality::FullHd => "1080p",
        Quality::Hd => "720p",
        Quality::Auto | Quality::Unspecified => "Auto",
    }
}

fn method_name(method: &core::PlaybackMethod) -> &'static str {
    use core::PlaybackMethod as Method;
    match method {
        Method::DirectPlay => "Direct play",
        Method::DirectStream => "Direct stream",
        Method::Transcode => "Converted",
        Method::Unspecified => "Unknown",
    }
}

/// After the original failed, later changes must not ask for it again.
fn converted_quality(quality: &core::PlaybackQuality) -> core::PlaybackQuality {
    use core::PlaybackQuality as Quality;
    match quality {
        Quality::Original => Quality::UltraHd,
        Quality::Auto | Quality::Unspecified => Quality::FullHd,
        fixed => fixed.clone(),
    }
}

#[test]
fn a_failed_original_is_never_asked_for_again() {
    use core::PlaybackQuality as Quality;
    assert_eq!(converted_quality(&Quality::Auto), Quality::FullHd);
    assert_eq!(converted_quality(&Quality::Original), Quality::UltraHd);
    assert_eq!(converted_quality(&Quality::Hd), Quality::Hd);
}

/// Position of the chosen audio among the file's own audio tracks.
fn audio_ordinal(tracks: &[core::PlaybackTrack], id: Option<&str>) -> Option<usize> {
    tracks
        .iter()
        .filter(|track| track.kind == core::PlaybackTrackKind::Audio)
        .position(|track| match id {
            Some(id) => track.id == id,
            None => track.selected,
        })
}

fn request_embedded_audio(
    tracks: &[core::PlaybackTrack],
    id: Option<&str>,
    select: impl FnOnce(usize),
) {
    // Media reapplies this ordinal when additional streams are discovered.
    if let Some(index) = audio_ordinal(tracks, id) {
        select(index);
    }
}

#[test]
fn embedded_audio_is_found_by_its_place_among_audio_tracks() {
    let track = |id: &str, kind, selected| core::PlaybackTrack {
        id: id.into(),
        kind,
        selected,
        ..Default::default()
    };
    let tracks = [
        track("text", core::PlaybackTrackKind::Subtitle, true),
        track("one", core::PlaybackTrackKind::Audio, false),
        track("two", core::PlaybackTrackKind::Audio, true),
    ];
    assert_eq!(audio_ordinal(&tracks, None), Some(1));
    assert_eq!(audio_ordinal(&tracks, Some("one")), Some(0));
    assert_eq!(audio_ordinal(&tracks, Some("text")), None);
    let mut requested = None;
    request_embedded_audio(&tracks, None, |index| requested = Some(index));
    assert_eq!(requested, Some(1));
}

fn video_timeout(preroll: bool, seeking: bool, held: bool, elapsed: Duration) -> bool {
    let seconds = if preroll {
        20
    } else if seeking {
        8
    } else if held {
        return false;
    } else {
        10
    };
    elapsed >= Duration::from_secs(seconds)
}

struct VideoTiming {
    watchdog: Cell<Instant>,
    picture: Cell<Option<Instant>>,
    observed: Cell<bool>,
}

impl VideoTiming {
    fn new(now: Instant) -> Self {
        Self {
            watchdog: Cell::new(now),
            picture: Cell::new(None),
            observed: Cell::new(false),
        }
    }

    fn reset(&self, now: Instant) {
        self.watchdog.set(now);
        self.picture.set(None);
    }

    fn advance(&self, now: Instant, fresh: bool, held: bool) {
        if fresh || held {
            self.watchdog.set(now);
        }
        if fresh {
            self.picture.set(Some(now));
            self.observed.set(false);
        }
    }

    fn recent(&self, now: Instant) -> bool {
        self.picture
            .get()
            .is_some_and(|picture| now.duration_since(picture) <= Duration::from_secs(2))
    }

    fn take_observation(&self, now: Instant) -> bool {
        self.recent(now) && !self.observed.replace(true)
    }

    fn report(&self, now: Instant, ticks: u64, paused: bool, scrub: bool) -> Option<Event> {
        if paused || scrub || self.recent(now) {
            periodic_report(ticks, paused, scrub)
        } else {
            None
        }
    }
}

#[test]
fn pause_suspends_the_watchdog_without_authorizing_audio_only_progress() {
    let start = Instant::now();
    let timing = VideoTiming::new(start);
    let mut timeline = Timeline::new(0, 5000, Some(60000));
    timing.advance(start, true, false);
    assert!(timing.take_observation(start));
    timeline.observe(5100);
    assert!(!timing.take_observation(start + Duration::from_millis(200)));
    let pause = start + Duration::from_secs(5);
    timing.advance(pause, false, true);
    let exit = start + Duration::from_secs(30);
    timing.advance(exit, false, true);
    assert_eq!(timing.watchdog.get(), exit);
    assert!(!timing.recent(exit));
    assert_eq!(timing.report(exit, 30, true, false), Some(Event::Heartbeat));
    if timing.take_observation(exit) {
        timeline.observe(10100);
    }
    assert_eq!(timeline.freeze(), 5100);
    assert_eq!(timing.report(exit, 40, false, false), None);
    timing.advance(exit, true, false);
    assert!(timing.take_observation(exit));
}

#[test]
fn a_seek_or_start_has_a_deadline_even_when_paused() {
    let elapsed = Duration::from_secs;
    assert!(!video_timeout(true, false, false, elapsed(19)));
    assert!(video_timeout(true, false, true, elapsed(20)));
    assert!(video_timeout(false, true, true, elapsed(8)));
    assert!(!video_timeout(false, false, true, elapsed(120)));
    assert!(video_timeout(false, false, false, elapsed(10)));
}

impl Player {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        parent: &gtk::Window,
        pages: &gtk::Stack,
        client: Arc<core::Client>,
        item_id: String,
        title: &str,
        scope: core::SourceLibraryScope,
        start: Start,
        on_close: impl Fn(&str) + 'static,
    ) -> Result<Rc<Self>, &'static str> {
        let _diagnostic = diagnostic_span("open.begin", "open.end");
        let startup = Instant::now();
        const PLAYER_UNAVAILABLE: &str =
            "Couldn’t open the video player. Check your Screenroom installation.";
        const MISSING_COMPONENTS: &str =
            "Required video components are missing. Check your Screenroom installation.";
        let record_open = |failure| {
            core::record_native_playback_failure(core::NativePlaybackStage::OpenPlayer, failure);
        };
        crate::media::init().map_err(|_| {
            record_open(core::NativePlaybackFailure::Initialization);
            eprintln!("GStreamer initialization failed");
            PLAYER_UNAVAILABLE
        })?;
        let media = Media::new().map_err(|element| {
            record_open(core::NativePlaybackFailure::MissingComponent);
            eprintln!("Required GStreamer element unavailable: {element}");
            MISSING_COMPONENTS
        })?;
        let caps = crate::media::capabilities();
        if !caps.mp4 || !caps.h264 || !caps.aac || !crate::media::has("souphttpsrc") {
            record_open(core::NativePlaybackFailure::MissingComponent);
            eprintln!("Required GStreamer support: HTTP, MP4, H.264 and AAC");
            return Err(MISSING_COMPONENTS);
        }
        let stage = gtk::Overlay::new();
        stage.add_css_class("native-player");
        stage.set_focusable(true);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        top.add_css_class("player-header");
        let heading = crate::home::label(title, "row-heading");
        heading.set_wrap(false);
        heading.set_ellipsize(gtk::pango::EllipsizeMode::End);
        heading.set_width_chars(1);
        heading.set_hexpand(true);
        let fullscreen = icon_button("fullscreen", "Enter fullscreen");
        let close = icon_button("back", "Back to details");
        top.append(&close);
        top.append(&heading);
        let picture = media.video.clone();
        let video_size = video_size(&picture);
        stage.set_child(Some(&video_size.0));
        stage.add_overlay(&media.captions);
        stage.set_measure_overlay(&media.captions, false);
        let header = chrome(&top, gtk::Align::Start);
        stage.add_overlay(&header);
        stage.set_measure_overlay(&header, false);
        let bottom = gtk::Box::new(gtk::Orientation::Vertical, 4);
        bottom.add_css_class("player-footer");
        let status = crate::home::label("", "muted");
        status.set_visible(false);
        status.set_wrap(true);
        status.set_max_width_chars(70);
        status.set_justify(gtk::Justification::Center);
        let feedback = gtk::Box::new(gtk::Orientation::Vertical, 12);
        feedback.add_css_class("player-feedback");
        feedback.set_halign(gtk::Align::Center);
        feedback.set_valign(gtk::Align::Center);
        feedback.set_can_target(false);
        let activity = dots::Activity::status("Loading video");
        let feedback_icon = dots::Icon::new("error", 60);
        feedback_icon.set_visible(false);
        status.set_halign(gtk::Align::Center);
        feedback.append(&feedback_icon);
        feedback.append(&activity);
        feedback.append(&status);
        stage.add_overlay(&feedback);
        stage.set_measure_overlay(&feedback, false);
        let times = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        times.add_css_class("player-times");
        let elapsed = dots::Digits::new("", 21.0);
        elapsed.set_width_request(132);
        let time = crate::home::label("", "muted");
        time.set_width_chars(8);
        time.set_wrap(false);
        time.set_valign(gtk::Align::Center);
        times.append(&elapsed);
        let seek = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
        seek.set_increments(10_000., 10_000.);
        seek.set_sensitive(false);
        let hint =
            crate::playback_state::resume_hint(start.beginning, start.progress, start.runtime_ms);
        if let Some((shown, total)) = hint {
            seek.set_range(0., total as f64);
            seek.set_value(shown as f64);
            let spoken = format!("{}% complete", start.progress.unwrap_or_default());
            seek.update_property(&[gtk::accessible::Property::ValueText(&spoken)]);
            if start.runtime_ms.is_some_and(|ms| ms > 0) {
                elapsed.set_text(&clock(shown));
                time.set_text(&clock(total));
            } else {
                time.set_text(&format!("{shown}%"));
            }
        } else if !start.beginning {
            seek.set_opacity(0.);
        }
        seek.set_draw_value(false);
        crate::home::accessible_label(&seek, "Playback position");
        seek.add_css_class("seek");
        times.append(&seek_meter(&seek));
        times.append(&time);
        bottom.append(&times);
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let play = icon_button("pause", "Pause");
        play.add_css_class("main-transport");
        let backward = icon_button("backward", "Back 10 seconds");
        let forward = icon_button("forward", "Forward 10 seconds");
        for button in [&play, &backward, &forward] {
            button.set_sensitive(false);
        }
        let mute = gtk::ToggleButton::new();
        mute.set_child(Some(&dots::Icon::new("volume", 30)));
        mute.add_css_class("player-icon");
        name_control(&mute, "Mute");
        let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.05);
        volume.set_width_request(120);
        volume.set_value(1.0);
        volume.set_draw_value(false);
        crate::home::accessible_label(&volume, "Volume");
        controls.append(&backward);
        controls.append(&play);
        controls.append(&forward);
        controls.append(&mute);
        let inline = gtk::Scale::new(gtk::Orientation::Horizontal, Some(&volume.adjustment()));
        inline.set_draw_value(false);
        inline.add_css_class("inline-volume");
        inline.set_width_request(100);
        crate::home::accessible_label(&inline, "Playback volume");
        controls.append(&inline);
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        controls.append(&spacer);
        let subtitles = icon_button("subtitles", "Choose subtitles");
        controls.append(&subtitles);
        let settings = gtk::MenuButton::builder()
            .child(&dots::Icon::new("settings", 30))
            .build();
        settings.add_css_class("player-icon");
        name_control(&settings, "Audio, subtitles and playback settings");
        controls.append(&settings);
        controls.append(&fullscreen);
        bottom.append(&controls);
        let footer = chrome(&bottom, gtk::Align::End);
        stage.add_overlay(&footer);
        stage.set_measure_overlay(&footer, false);
        let notes = gtk::Box::new(gtk::Orientation::Vertical, 8);
        notes.add_css_class("player-notes");
        notes.set_halign(gtk::Align::Start);
        notes.set_valign(gtk::Align::Start);
        notes.set_can_target(false);
        notes.set_margin_start(16);
        let numbers = crate::home::label("", "player-numbers");
        numbers.set_visible(false);
        notes.append(&numbers);
        stage.add_overlay(&notes);
        stage.set_measure_overlay(&notes, false);
        let menu = gtk::Popover::new();
        menu.add_css_class("player-menu");
        menu.set_has_arrow(false);
        menu.set_position(gtk::PositionType::Top);
        settings.set_popover(Some(&menu));
        let options = gtk::Box::new(gtk::Orientation::Vertical, 4);
        options.set_margin_top(6);
        options.set_margin_bottom(6);
        options.set_margin_start(6);
        options.set_margin_end(6);
        let tracks = crate::home::column(4);
        let menu_target = settings.downgrade();
        let choices = tracks.downgrade();
        subtitles.connect_clicked(move |_| {
            if let Some(menu) = menu_target.upgrade() {
                menu.popup();
                if let Some(choices) = choices.upgrade() {
                    let mut child = choices.first_child();
                    while let Some(widget) = child {
                        if widget.widget_name() == "subtitle-off" {
                            widget.grab_focus();
                            break;
                        }
                        child = widget.next_sibling();
                    }
                }
            }
        });
        options.append(&video_size.1);
        options.append(&tracks);
        options.append(&crate::home::label("Volume", "muted"));
        options.append(&volume);
        let check = menu_button("Check playback");
        let retry_create = menu_button("Retry playback");
        let retry_update = menu_button("Retry playback change");
        let fallback = menu_button("Try a compatible format");
        fallback.set_sensitive(false);
        retry_create.set_visible(false);
        retry_update.set_visible(false);
        options.append(&check);
        options.append(&retry_create);
        options.append(&retry_update);
        options.append(&fallback);
        let stop = menu_button("Stop playback");
        options.append(&stop);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .max_content_height(440)
            .max_content_width(360)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .child(&options)
            .build();
        menu.set_child(Some(&scroll));
        let quality = QUALITY.with_borrow(Clone::clone);
        let (commands, receiver) = tokio::sync::mpsc::channel(16);
        let (sender, mut replies) = tokio::sync::mpsc::channel(16);
        let next = start.next.zip(start.next_client).map(|(callback, client)| {
            up_next::Next::new(client, item_id.clone(), scope.clone(), callback)
        });
        crate::backend::runtime().spawn(control(
            client,
            core::CreatePlaybackSessionRequest {
                request_id: uuid::Uuid::new_v4().to_string(),
                item_id: item_id.clone(),
                scope: Some(scope),
                client_capabilities: Some(caps),
                start_policy: if start.beginning {
                    core::PlaybackStartPolicy::Beginning
                } else {
                    core::PlaybackStartPolicy::Resume
                },
                position_ms: None,
                quality: Some(quality.clone()),
            },
            receiver,
            sender,
        ));
        let player = Rc::new(Self {
            item_id,
            item_title: title.to_string(),
            window: parent.downgrade(),
            display_hold: RefCell::default(),
            window_signals: RefCell::new(Vec::new()),
            previous_focus: gtk::prelude::GtkWindowExt::focus(parent)
                .map(|focus| focus.downgrade()),
            was_fullscreen: parent.is_fullscreen(),
            previous_title: parent.title(),
            media: RefCell::new(Rc::new(media)),
            startup,
            status,
            elapsed,
            time,
            notes,
            numbers,
            seek,
            tracks,
            retry_create,
            retry_update,
            fallback,
            play,
            skips: [backward.clone(), forward.clone()],
            stage,
            header,
            footer,
            menu,
            activity,
            feedback_icon,
            feedback,
            check: check.clone(),
            fullscreen: fullscreen.clone(),
            subtitles,
            inline_volume: inline,
            last_activity: Cell::new(Instant::now()),
            motion_activity: MotionActivity::default(),
            accessible_chrome: Cell::new(None),
            scrubbing: Cell::new(false),
            scrub: Cell::default(),
            cancelling_seek: Cell::new(false),
            resume_after_seek: Cell::new(false),
            presentation_timer: RefCell::default(),
            tick_timer: RefCell::default(),
            commands,
            session: RefCell::default(),
            timeline: RefCell::default(),
            revision: Cell::new(0),
            attached: Cell::new(false),
            busy: Cell::new(false),
            reports: ReportQueue::default(),
            denied: Cell::new(true),
            allow_update: Cell::new(false),
            closed: Cell::new(false),
            started: Cell::new(false),
            first_frame: Cell::new(false),
            playing_state: Cell::new(false),
            paused: Cell::new(false),
            seeking: Cell::new(false),
            jump: Cell::new(None),
            preroll: Cell::new(false),
            initial_seek: Cell::new(false),
            fallback_used: Cell::new(false),
            recovering: Cell::new(false),
            reloaded: Cell::new(false),
            failed_during_report: Cell::new(false),
            buffering: Cell::new(false),
            last_frame: Cell::new(0),
            timing: VideoTiming::new(startup),
            quality: RefCell::new(quality),
            local_audio: RefCell::default(),
            entered_fullscreen: Cell::new(!parent.is_fullscreen()),
            was_active: Cell::new(false),
            ticks: Cell::new(0),
            watch: RefCell::default(),
            on_close: Box::new(on_close),
            next,
        });
        player.bind_next();
        player.refresh_accessible_chrome();
        for revealer in [&player.header, &player.footer] {
            let weak = Rc::downgrade(&player);
            revealer.connect_reveal_child_notify(move |_| {
                if let Some(player) = weak.upgrade() {
                    player.refresh_accessible_chrome();
                }
            });
            let weak = Rc::downgrade(&player);
            revealer.connect_child_revealed_notify(move |_| {
                if let Some(player) = weak.upgrade() {
                    player.refresh_accessible_chrome();
                }
            });
        }
        let weak = Rc::downgrade(&player);
        let application_hold = parent.application().map(|app| app.hold());
        gtk::glib::MainContext::default().spawn_local(async move {
            let _application_hold = application_hold;
            while let Some(reply) = replies.recv().await {
                // A replacement player may already own the window when Stop completes.
                if reply.stop_confirmed == Some(true)
                    && let Some(refresh) = &start.on_saved
                {
                    refresh();
                }
                let Some(player) = weak.upgrade() else {
                    continue;
                };
                if reply.stop_confirmed.is_some() {
                    (player.on_close)(reply.message);
                    if let Some(next) = &player.next {
                        next.stopped(&player, reply.message);
                    }
                } else if !player.closed.get() {
                    let _diagnostic = diagnostic_span("reply.accept.begin", "reply.accept.end");
                    player.accept(reply);
                }
            }
        });
        let weak = Rc::downgrade(&player);
        close.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.close("player_exit");
            }
        });
        let weak = Rc::downgrade(&player);
        stop.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.close("player_exit");
            }
        });
        let weak = Rc::downgrade(&player);
        let close_signal = parent.connect_close_request(move |_| {
            if let Some(p) = weak.upgrade() {
                p.close("player_exit");
            }
            gtk::glib::Propagation::Proceed
        });
        let weak = Rc::downgrade(&player);
        let active_signal = parent.connect_is_active_notify(move |window| {
            if let Some(p) = weak.upgrade() {
                if window.is_active() {
                    p.was_active.set(true);
                } else if p.closed.get() {
                    p.leave();
                } else if p.was_active.get() {
                    // Let popup focus settle, but never exempt an open menu from background stop.
                    let weak = Rc::downgrade(&p);
                    gtk::glib::idle_add_local_once(move || {
                        if let Some(p) = weak.upgrade()
                            && p.window.upgrade().is_some_and(|window| !window.is_active())
                        {
                            p.close("background");
                        }
                    });
                }
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&player);
        let mute_button = mute.downgrade();
        let menu_button = settings.downgrade();
        let back_button = close.downgrade();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            use crate::home::navigation;
            use gtk::gdk::Key;
            use gtk::glib::Propagation;
            let Some(p) = weak.upgrade() else {
                return gtk::glib::Propagation::Proceed;
            };
            let Some(window) = p.window.upgrade() else {
                return gtk::glib::Propagation::Proceed;
            };
            if p.closed.get() {
                if navigation::back(key, modifiers)
                    || matches!(key, Key::AudioStop | Key::BackSpace)
                {
                    p.leave();
                    return Propagation::Stop;
                }
                if matches!(key, Key::Up | Key::Down | Key::Left | Key::Right) {
                    navigation::move_focus(&p.stage, key);
                    return Propagation::Stop;
                }
                if navigation::select(key)
                    && gtk::prelude::GtkWindowExt::focus(&window).is_some_and(|w| w.activate())
                {
                    return Propagation::Stop;
                }
                return Propagation::Proceed;
            }
            let hidden = !p.footer.reveals_child();
            idle_receipt(IdleRevealOrigin::Key, None, p.last_activity.get().elapsed());
            p.reveal();
            if navigation::back(key, modifiers) || key == Key::BackSpace {
                if p.scrubbing.get() {
                    p.finish_scrub(false);
                    return Propagation::Stop;
                }
                use screenroom_linux::player_presentation::{Escape, escape};
                // Fullscreen the player entered by itself ends with the player, in one step.
                let chosen = window.is_fullscreen() && !p.entered_fullscreen.get();
                match escape(p.menu.is_visible(), chosen && !p.was_fullscreen) {
                    Escape::Menu => p.menu.popdown(),
                    Escape::Fullscreen => window.unfullscreen(),
                    Escape::Exit => p.close("player_exit"),
                }
                return gtk::glib::Propagation::Stop;
            }
            let focus = gtk::prelude::GtkWindowExt::focus(&window);
            match key {
                Key::AudioPlay => p.play.emit_clicked(),
                Key::AudioPause => {
                    if !p.paused.get() {
                        p.play.emit_clicked();
                    }
                }
                Key::AudioStop => p.close("player_exit"),
                Key::AudioRewind => p.seek_relative(false),
                Key::AudioForward => p.seek_relative(true),
                Key::AudioMute => {
                    if let Some(mute) = mute_button.upgrade() {
                        mute.set_active(!mute.is_active());
                    }
                }
                _ => {
                    if matches!(key, Key::Up | Key::Down | Key::Left | Key::Right)
                        || navigation::select(key)
                    {
                        window.set_focus_visible(true);
                        if hidden {
                            if !p.play.grab_focus()
                                && let Some(back) = back_button.upgrade()
                            {
                                back.grab_focus();
                            }
                            return Propagation::Stop;
                        }
                    }
                    if p.menu.is_visible() {
                        if matches!(key, Key::Up | Key::Down)
                            && navigation::move_focus(&p.menu, key)
                        {
                            return Propagation::Stop;
                        }
                        if navigation::select(key) && focus.as_ref().is_some_and(|w| w.activate()) {
                            return Propagation::Stop;
                        }
                        return Propagation::Proceed;
                    }
                    if matches!(key, Key::f | Key::F) {
                        p.fullscreen.emit_clicked();
                        return Propagation::Stop;
                    }
                    if matches!(key, Key::i | Key::I | Key::Info) {
                        p.numbers.set_visible(!p.numbers.is_visible());
                        p.refresh_numbers();
                        return Propagation::Stop;
                    }
                    if focus
                        .as_ref()
                        .is_none_or(|w| w == p.stage.upcast_ref::<gtk::Widget>())
                    {
                        match key {
                            Key::space
                            | Key::Return
                            | Key::KP_Enter
                            | Key::Select
                            | Key::SelectButton => p.play.emit_clicked(),
                            Key::Left | Key::Right if p.paused.get() && p.seek.is_sensitive() => {
                                p.seek.grab_focus();
                                p.begin_scrub();
                                let step = if key == Key::Right { 10_000. } else { -10_000. };
                                let target =
                                    (p.seek.value() + step).clamp(0., p.seek.adjustment().upper());
                                p.scrub_to(target);
                            }
                            Key::Left => p.seek_relative(false),
                            Key::Right => p.seek_relative(true),
                            Key::Down => {
                                if !p.play.grab_focus()
                                    && let Some(settings) = menu_button.upgrade()
                                {
                                    settings.grab_focus();
                                }
                            }
                            Key::Up => {
                                if let Some(close) = back_button.upgrade() {
                                    close.grab_focus();
                                }
                            }
                            _ => return Propagation::Proceed,
                        }
                        return Propagation::Stop;
                    }
                    if navigation::select(key) {
                        p.finish_scrub(true);
                        if focus.as_ref().is_some_and(|w| w.is::<gtk::Scale>()) {
                            p.play.grab_focus();
                        } else if let Some(menu) = menu_button
                            .upgrade()
                            .filter(|menu| focus.as_ref().is_some_and(|w| w.is_ancestor(menu)))
                        {
                            menu.popup();
                        } else if !focus.as_ref().is_some_and(|w| w.activate()) {
                            return Propagation::Proceed;
                        }
                        return Propagation::Stop;
                    }
                    if matches!(key, Key::Left | Key::Right)
                        && focus.as_ref().is_some_and(|w| w.is::<gtk::Scale>())
                    {
                        return Propagation::Proceed;
                    }
                    if matches!(key, Key::Left | Key::Right | Key::Up | Key::Down) {
                        // At an edge focus stays put: the bare picture shows none.
                        navigation::move_focus(&p.stage, key);
                        return Propagation::Stop;
                    }
                    return Propagation::Proceed;
                }
            }
            Propagation::Stop
        });
        player.stage.add_controller(keys);
        let weak = Rc::downgrade(&player);
        fullscreen.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade().and_then(|p| p.window.upgrade()) {
                if window.is_fullscreen() {
                    window.unfullscreen();
                } else {
                    if let Some(p) = weak.upgrade() {
                        p.entered_fullscreen.set(false);
                    }
                    window.fullscreen();
                }
            }
        });
        let weak = Rc::downgrade(&player);
        let fullscreen_signal = parent.connect_fullscreened_notify(move |_| {
            if let Some(p) = weak.upgrade() {
                p.refresh_presentation();
            }
        });
        player
            .window_signals
            .replace(vec![close_signal, active_signal, fullscreen_signal]);
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&player);
        motion.connect_motion(move |_, x, y| {
            if let Some(p) = weak.upgrade() {
                idle_receipt(
                    IdleRevealOrigin::Motion,
                    Some((x, y)),
                    p.last_activity.get().elapsed(),
                );
                if p.motion_activity.moved(x, y) {
                    p.reveal();
                }
            }
        });
        let weak = Rc::downgrade(&player);
        motion.connect_enter(move |_, x, y| {
            if let Some(p) = weak.upgrade() {
                idle_receipt(
                    IdleRevealOrigin::Motion,
                    Some((x, y)),
                    p.last_activity.get().elapsed(),
                );
                if p.motion_activity.moved(x, y) {
                    p.reveal();
                }
            }
        });
        let weak = Rc::downgrade(&player);
        motion.connect_leave(move |_| {
            if let Some(p) = weak.upgrade() {
                p.motion_activity.left();
            }
        });
        player.stage.add_controller(motion);
        let pointer = gtk::GestureClick::new();
        pointer.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&player);
        pointer.connect_pressed(move |_, _, _, _| {
            if let Some(p) = weak.upgrade() {
                idle_receipt(
                    IdleRevealOrigin::StagePress,
                    None,
                    p.last_activity.get().elapsed(),
                );
                p.reveal();
            }
        });
        player.stage.add_controller(pointer);
        let scrub = gtk::EventControllerLegacy::new();
        scrub.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&player);
        scrub.connect_event(move |_, event| {
            if let Some(p) = weak.upgrade() {
                match event.event_type() {
                    gtk::gdk::EventType::ButtonPress | gtk::gdk::EventType::TouchBegin => {
                        p.begin_scrub();
                        idle_receipt(
                            IdleRevealOrigin::ScrubPress,
                            None,
                            p.last_activity.get().elapsed(),
                        );
                        p.reveal();
                    }
                    gtk::gdk::EventType::ButtonRelease
                    | gtk::gdk::EventType::TouchEnd
                    | gtk::gdk::EventType::TouchCancel => {
                        p.finish_scrub(event.event_type() != gtk::gdk::EventType::TouchCancel);
                        idle_receipt(
                            IdleRevealOrigin::ScrubRelease,
                            None,
                            p.last_activity.get().elapsed(),
                        );
                        p.reveal();
                    }
                    _ => {}
                }
            }
            gtk::glib::Propagation::Proceed
        });
        player.seek.add_controller(scrub);
        let weak = Rc::downgrade(&player);
        player.seek.connect_has_focus_notify(move |scale| {
            if !scale.has_focus()
                && let Some(player) = weak.upgrade()
            {
                player.finish_scrub(false);
            }
        });
        let weak = Rc::downgrade(&player);
        player.menu.connect_closed(move |_| {
            if let Some(p) = weak.upgrade() {
                idle_receipt(
                    IdleRevealOrigin::MenuClosed,
                    None,
                    p.last_activity.get().elapsed(),
                );
                p.reveal();
            }
        });
        let weak = Rc::downgrade(&player);
        backward.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.seek_relative(false);
            }
        });
        let weak = Rc::downgrade(&player);
        forward.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.seek_relative(true);
            }
        });
        let weak = Rc::downgrade(&player);
        player.play.connect_clicked(move |_| {
            let Some(p) = weak.upgrade() else { return };
            if p.scrubbing.get() {
                p.finish_scrub(true);
                return;
            }
            if !p.can_pause() {
                return;
            }
            p.observe();
            if let Some(state) = toggle_pause(&p.paused, p.preroll.get(), p.buffering.get())
                && p.media().pipeline.set_state(state).is_err()
            {
                p.media_error();
                return;
            }
            p.refresh_presentation();
            p.send(Command::Report(
                if p.paused.get() {
                    Event::Paused
                } else {
                    Event::Resumed
                },
                p.observation(),
            ));
        });
        let weak = Rc::downgrade(&player);
        mute.connect_toggled(move |button| {
            if let Some(p) = weak.upgrade() {
                p.media().pipeline.set_property("mute", button.is_active());
                if let Some(icon) = button.child().and_downcast::<dots::Icon>() {
                    icon.change(if button.is_active() {
                        "muted"
                    } else {
                        "volume"
                    });
                }
                name_control(button, if button.is_active() { "Unmute" } else { "Mute" });
            }
        });
        let weak = Rc::downgrade(&player);
        volume.connect_value_changed(move |scale| {
            if let Some(p) = weak.upgrade() {
                p.media().pipeline.set_property("volume", scale.value());
            }
        });
        let weak = Rc::downgrade(&player);
        player.seek.connect_change_value(move |scale, _, value| {
            if let Some(p) = weak.upgrade() {
                let value = value.clamp(0., scale.adjustment().upper());
                if !p.scrubbing.get() && scale.has_focus() {
                    p.begin_scrub();
                }
                p.scrub_to(value);
            }
            gtk::glib::Propagation::Stop
        });
        let weak = Rc::downgrade(&player);
        check.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.send(Command::Check);
            }
        });
        let weak = Rc::downgrade(&player);
        player.retry_create.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.send(Command::Create);
            }
        });
        let weak = Rc::downgrade(&player);
        player.retry_update.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.send(Command::RetryUpdate);
            }
        });
        let weak = Rc::downgrade(&player);
        player.fallback.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade()
                && (p.ready() || p.denied.get())
                && !p.seeking.get()
                && p.allow_update.get()
                && !p.busy.get()
                && !p.fallback_used.get()
            {
                p.recovering.set(true);
                p.recover();
            }
        });
        let weak = Rc::downgrade(&player);
        let timer = gtk::glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(p) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            if p.closed.get() {
                return gtk::glib::ControlFlow::Break;
            }
            p.tick();
            gtk::glib::ControlFlow::Continue
        });
        player.tick_timer.replace(Some(timer));
        let weak = Rc::downgrade(&player);
        let timer = gtk::glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(p) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            p.refresh_video();
            if p.scrubbing.get() {
                p.preview_scrub();
            } else if let Some(target) = p.jump.get() {
                p.seek_to(target);
            }
            if p.closed.get() {
                return gtk::glib::ControlFlow::Break;
            }
            if let Some(state) = diagnostics() {
                use std::sync::atomic::Ordering::Relaxed;
                if let Ok(previous) = state
                    .heartbeats
                    .fetch_update(Relaxed, Relaxed, |value| (value < 300).then(|| value + 1))
                    && previous % 5 == 0
                {
                    diagnostic_event("gtk.heartbeat");
                }
            }
            p.refresh_presentation();
            p.refresh_overlays();
            gtk::glib::ControlFlow::Continue
        });
        player.presentation_timer.replace(Some(timer));
        pages.add_child(&player.stage);
        pages.set_visible_child(&player.stage);
        parent.set_title(Some(title));
        player.refresh_accessible_chrome();
        player.was_active.set(parent.is_active());
        parent.fullscreen();
        player.send(Command::Create);
        player.stage.grab_focus();
        Ok(player)
    }

    fn refresh_accessible_chrome(&self) {
        if self.closed.get() {
            return;
        }
        let description = chrome_description([
            self.header.reveals_child(),
            self.header.is_child_revealed(),
            self.footer.reveals_child(),
            self.footer.is_child_revealed(),
        ]);
        if self.accessible_chrome.replace(Some(description)) != Some(description)
            && let Some(window) = self.window.upgrade()
        {
            window.update_property(&[gtk::accessible::Property::Description(description)]);
        }
    }

    fn reveal(&self) {
        if self.closed.get() {
            return;
        }
        self.last_activity.set(Instant::now());
        self.refresh_presentation();
    }

    fn keep_awake(&self, active: bool) {
        if !active {
            if let Some((app, cookie)) = self.display_hold.take()
                && cookie != 0
            {
                app.uninhibit(cookie);
            }
        } else if self.display_hold.borrow().is_none()
            && let Some(window) = self.window.upgrade()
            && let Some(app) = window.application()
        {
            let cookie = app.inhibit(
                Some(&window),
                gtk::ApplicationInhibitFlags::IDLE,
                Some("Playing video"),
            );
            self.display_hold.replace(Some((app, cookie)));
        }
    }

    fn refresh_presentation(&self) {
        if self.closed.get() {
            return;
        }
        use screenroom_linux::player_presentation::{Feedback, Visibility, inhibit_idle};
        self.keep_awake(inhibit_idle(
            self.attached.get(),
            self.started.get(),
            self.paused.get(),
            self.denied.get(),
        ));
        self.inline_volume.set_visible(self.stage.width() >= 720);
        self.subtitles.set_visible(self.stage.width() >= 560);
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let focus_in_controls = || {
            gtk::prelude::GtkWindowExt::focus(&window).is_some_and(|focus| {
                focus.is_ancestor(&self.header) || focus.is_ancestor(&self.footer)
            })
        };
        let state = Visibility {
            paused: self.paused.get(),
            // Background progress reports must not reveal idle controls.
            busy: self.recovering.get() || self.busy.get() && !self.attached.get(),
            blocked: self.denied.get(),
            preparing: !self.ready() || self.seeking.get(),
            scrubbing: self.scrubbing.get(),
            menu: self.menu.is_visible(),
        };
        let idle = self.last_activity.get().elapsed();
        let visible = state.show_with_focus(idle, focus_in_controls(), || self.stage.grab_focus());
        idle_decision(
            idle,
            [
                self.paused.get(),
                state.busy,
                self.denied.get(),
                self.preroll.get(),
                self.started.get(),
                self.menu.is_visible(),
                self.menu.is_mapped(),
                focus_in_controls(),
                window.gets_focus_visible(),
                self.scrubbing.get(),
                visible,
                state.preparing,
            ],
            || {
                [
                    self.header.reveals_child(),
                    self.header.is_child_revealed(),
                    self.footer.reveals_child(),
                    self.footer.is_child_revealed(),
                ]
            },
        );
        for chrome in [&self.header, &self.footer] {
            chrome.set_reveal_child(visible);
            chrome.set_can_target(visible);
            chrome.set_sensitive(visible);
        }
        let feedback = state.feedback(self.buffering.get());
        self.activity.set_visible(feedback == Feedback::Loading);
        self.feedback_icon.set_visible(feedback == Feedback::Error);
        self.status.set_visible(feedback == Feedback::Error);
        self.feedback.set_visible(feedback != Feedback::None);
        self.check
            .set_visible(self.denied.get() && self.session.borrow().is_some());
        if let Some(icon) = self.play.child().and_downcast::<dots::Icon>() {
            icon.change(if self.paused.get() { "play" } else { "pause" });
        }
        name_control(
            &self.play,
            if self.paused.get() { "Resume" } else { "Pause" },
        );
        let fullscreen = window.is_fullscreen();
        if let Some(icon) = self.fullscreen.child().and_downcast::<dots::Icon>() {
            icon.change(if fullscreen { "restore" } else { "fullscreen" });
        }
        name_control(
            &self.fullscreen,
            if fullscreen {
                "Exit fullscreen"
            } else {
                "Enter fullscreen"
            },
        );
    }

    fn refresh_overlays(&self) {
        self.media().refresh_captions();
        let lowered = if self.header.reveals_child() {
            self.header.height() + 8
        } else {
            16
        };
        if self.notes.margin_top() != lowered {
            self.notes.set_margin_top(lowered);
        }
        let raised = if self.footer.reveals_child() {
            self.footer.height() + 12
        } else {
            40
        };
        if self.media().captions.margin_bottom() != raised {
            self.media().captions.set_margin_bottom(raised);
        }
    }

    fn refresh_numbers(&self) {
        if self.numbers.is_visible() {
            let text = format!("{} · {}", self.mode(), self.media().numbers().line());
            self.numbers.set_text(&text);
        }
    }

    /// How the title plays and the quality it was asked for.
    pub fn mode(&self) -> String {
        let session = self.session.borrow();
        let Some(transport) = session.as_ref().and_then(|s| s.transport.as_ref()) else {
            return "Not playing".into();
        };
        let quality = transport
            .quality
            .as_ref()
            .map_or("no quality choice", quality_name);
        format!("{} · {quality}", method_name(&transport.method))
    }

    pub fn media(&self) -> Rc<Media> {
        self.media.borrow().clone()
    }

    fn ready(&self) -> bool {
        transport_ready(
            self.attached.get(),
            self.started.get(),
            self.preroll.get(),
            self.last_frame.get(),
        ) && !self.denied.get()
            && !self.closed.get()
            && !self.busy.get()
    }

    fn can_pause(&self) -> bool {
        // After startup, preserve pause intent through a reconnect without touching its pads.
        self.started.get()
            && self.attached.get()
            && !self.busy.get()
            && !self.seeking.get()
            && !self.denied.get()
            && !self.closed.get()
    }

    pub fn playing(&self) -> bool {
        self.ready() && !self.buffering.get() && !self.seeking.get() && self.jump.get().is_none()
    }

    /// The message on screen when playback cannot go on.
    pub fn failure(&self) -> Option<String> {
        (self.denied.get() && !self.busy.get() && !self.recovering.get())
            .then(|| self.status.text().into())
    }

    fn seek_relative(&self, forward: bool) {
        let timeline = self.timeline.borrow();
        let from = self
            .jump
            .get()
            .map_or(timeline.requested(), |target| target as u64);
        let target = crate::playback_state::skip(from, forward, timeline.duration);
        drop(timeline);
        self.seek_to(target as f64);
    }

    fn begin_scrub(&self) {
        if !self.ready() || self.seeking.get() || self.scrubbing.get() || self.jump.get().is_some()
        {
            return;
        }
        self.observe();
        if self.media().pipeline.set_state(gst::State::Paused).is_err() {
            self.media_error();
            return;
        }
        self.scrubbing.set(true);
    }

    fn scrub_to(&self, value: f64) {
        if self.scrubbing.get() {
            let mut scrub = self.scrub.get();
            scrub.target = Some(value.round() as u64);
            self.scrub.set(scrub);
            self.show_position();
        } else {
            self.seek_to(value);
        }
    }

    fn preview_scrub(&self) {
        let mut scrub = self.scrub.get();
        let position = scrub.preview(&self.timeline.borrow());
        self.scrub.set(scrub);
        if let Some(position) = position {
            // Unsupported keyframe seeks still allow an accurate seek on release.
            let _ = self.media().preview(position);
        }
    }

    fn finish_scrub(&self, commit: bool) {
        if !self.scrubbing.replace(false) {
            return;
        }
        let target = self.scrub.take().finish(&self.timeline.borrow(), commit);
        if let Some(target) = target {
            self.cancelling_seek.set(!commit);
            self.resume_after_seek.set(!self.paused.get());
            self.seek_to(target as f64);
            return;
        }
        self.resume_pipeline();
    }

    fn resume_pipeline(&self) {
        if self.attached.get()
            && !self.denied.get()
            && !self.paused.get()
            && !self.buffering.get()
            && self
                .media()
                .pipeline
                .set_state(gst::State::Playing)
                .is_err()
        {
            self.media_error();
        }
    }

    fn observation(&self) -> Observation {
        Observation {
            position: self.timeline.borrow().position,
            paused: self.paused.get(),
            muted: self.media().pipeline.property("mute"),
            volume: self
                .media()
                .pipeline
                .property::<f64>("volume")
                .clamp(0.0, 1.0),
        }
    }

    fn send(&self, command: Command) {
        if self.closed.get() || self.busy.get() {
            return;
        }
        if matches!(command, Command::Report(..)) && !self.started.get() {
            return;
        }
        let update = matches!(command, Command::Update(..));
        let Some(command) = self.reports.submit(command) else {
            self.busy.set(update);
            return;
        };
        self.busy.set(!self.reports.active.get());
        if self.commands.try_send(command).is_err() {
            self.reports.finish(false);
            self.busy.set(false);
            self.denied.set(true);
            self.detach();
            self.status
                .set_text("Playback control is unavailable. Close the player.");
        }
    }

    fn observe(&self) {
        if !self.attached.get()
            || self.last_frame.get() == 0
            || self.preroll.get()
            || self.denied.get()
            || self.paused.get()
            || self.scrubbing.get()
            || self.seeking.get()
            || self.jump.get().is_some()
            || !self.timing.take_observation(Instant::now())
        {
            return;
        }
        let position = {
            let _diagnostic = diagnostic_span("query.position.begin", "query.position.end");
            self.media().position()
        };
        if let Some(position) = position
            && self.timeline.borrow_mut().observe(position).is_none()
        {
            self.denied.set(true);
            self.detach();
            self.status.set_text(
                "Playback can’t continue from this point. Close the player and reopen the title.",
            );
        }
    }

    fn detach(&self) {
        self.jump.set(None);
        self.playing_state.set(false);
        self.resume_after_seek.set(false);
        self.cancelling_seek.set(false);
        self.scrubbing.set(false);
        self.scrub.take();
        self.keep_awake(false);
        let _diagnostic = diagnostic_span("detach.begin", "detach.end");
        {
            let _diagnostic = diagnostic_span("detach.null.begin", "detach.null.end");
            if self.attached.replace(false) {
                self.media().unload();
            }
        }
        self.buffering.set(false);
        self.preroll.set(false);
    }

    fn accept(self: &Rc<Self>, reply: Reply) {
        self.observe();
        self.busy.set(false);
        let deferred = self.reports.finish(!reply.blocked && reply.can_update);
        if self.failed_during_report.replace(false) && !reply.blocked {
            // A report acknowledgment must not restart a failed pipeline.
            self.session.replace(reply.session);
            return;
        }
        self.status.set_text(reply.message);
        self.retry_create.set_visible(reply.retry_create);
        self.retry_update.set_visible(reply.retry_update);
        self.denied.set(reply.blocked);
        self.allow_update.set(reply.can_update);
        if reply.blocked {
            self.detach();
        }
        if reply.blocked || !reply.can_update {
            self.recovering.set(false);
        }
        let Some(session) = reply.session else { return };
        if self.session.borrow().as_ref().is_some_and(|current| {
            current.session_id != session.session_id
                || current.transport_revision > session.transport_revision
        }) {
            self.media_error();
            return;
        }
        if self.recovering.get() {
            self.session.replace(Some(session));
            self.recover();
            return;
        }
        if let Some(command) = deferred {
            self.session.replace(Some(session));
            if matches!(command, Command::Update(..)) {
                self.allow_update.set(false);
            }
            self.send(command);
            return;
        }
        let changed = session
            .transport
            .as_ref()
            .is_some_and(|t| t.revision != self.revision.get() || !self.attached.get());
        if changed && !reply.blocked {
            self.observe();
            self.detach();
            if self.attach(&session).is_err() {
                self.session.replace(Some(session.clone()));
                self.media_error();
            }
        } else if session.transport.is_none() {
            self.detach();
        }
        self.render_tracks(&session);
        self.session.replace(Some(session));
        self.refresh_numbers();
    }

    fn attach(self: &Rc<Self>, session: &core::PlaybackSession) -> Result<(), ()> {
        let _diagnostic = diagnostic_span("attach.begin", "attach.end");
        let transport = session.transport.as_ref().ok_or(())?;
        let saved =
            (self.revision.get() == transport.revision).then(|| self.timeline.borrow().position);
        let mut timeline = Timeline::from_transport(transport, saved).ok_or(())?;
        if media_position(timeline.position, timeline.offset)
            .is_none_or(|ms| ms > gst::ClockTime::MAX.mseconds())
        {
            return Err(());
        }
        let caps = crate::media::capabilities();
        if transport.method != core::PlaybackMethod::DirectPlay && !caps.native_hls {
            return Err(());
        }
        if self.seeking.get() {
            timeline.stage_transport(self.timeline.borrow().position);
        }
        self.timeline.replace(timeline);
        if self.revision.replace(transport.revision) != transport.revision {
            self.local_audio.replace(None);
        }
        if self.watch.borrow().is_some() {
            let next = self.media().replacement().map_err(|_| ())?;
            self.watch.borrow_mut().take();
            self.media.replace(Rc::new(next));
        }
        let weak = Rc::downgrade(self);
        let guard = self
            .media()
            .pipeline
            .bus()
            .ok_or(())?
            .add_watch_local(move |_, message| {
                let Some(p) = weak.upgrade() else {
                    return gtk::glib::ControlFlow::Break;
                };
                p.bus(message);
                gtk::glib::ControlFlow::Continue
            })
            .map_err(|_| ())?;
        self.watch.replace(Some(guard));
        self.attached.set(true);
        self.initial_seek.set(false);
        self.preroll.set(true);
        self.timing.reset(Instant::now());
        self.last_frame.set(0);
        self.show_position();
        let subtitle = session
            .tracks
            .iter()
            .find(|t| t.selected && t.available && t.kind == core::PlaybackTrackKind::Subtitle)
            .filter(|t| t.subtitle_mode == Some(core::PlaybackSubtitleMode::Webvtt));
        if subtitle.is_some() && !caps.webvtt {
            return Err(());
        }
        let direct = transport.method == core::PlaybackMethod::DirectPlay;
        if direct {
            request_embedded_audio(
                &session.tracks,
                self.local_audio.borrow().as_deref(),
                |index| self.media().select_audio(index),
            );
        }
        let _diagnostic = diagnostic_span("attach.paused.begin", "attach.paused.end");
        self.media()
            .load(
                &transport.media_url,
                subtitle.and_then(|track| track.media_url.as_deref()),
                direct,
            )
            .map_err(|_| ())
    }

    fn direct_play(&self) -> bool {
        self.session
            .borrow()
            .as_ref()
            .and_then(|session| session.transport.as_ref())
            .is_some_and(|transport| transport.method == core::PlaybackMethod::DirectPlay)
    }

    fn bus(self: &Rc<Self>, message: &gst::MessageRef) {
        if self.closed.get() || self.denied.get() || self.recovering.get() || !self.attached.get() {
            return;
        }
        self.media().note(message);
        let pipeline = self.media().pipeline.clone();
        if matches!(message.view(), gst::MessageView::AsyncDone(_))
            && message.src() != Some(pipeline.upcast_ref())
        {
            return;
        }
        match message.view() {
            gst::MessageView::Error(_) => diagnostic_event("bus.error"),
            gst::MessageView::Eos(_) => diagnostic_event("bus.eos"),
            gst::MessageView::AsyncDone(_) => diagnostic_event("bus.async-done"),
            gst::MessageView::StateChanged(_)
                if message
                    .src()
                    .is_some_and(|src| src == pipeline.upcast_ref::<gst::Object>()) =>
            {
                diagnostic_event("bus.state-changed")
            }
            _ => {}
        }
        match message.view() {
            gst::MessageView::Error(error) => {
                let error = error.error();
                if reconnectable(&error) && self.retry_media() {
                    return;
                }
                if error.matches(gst::ResourceError::NotAuthorized) {
                    self.failed_during_report
                        .set(self.busy.get() || self.reports.active.get());
                    self.denied.set(true);
                    self.allow_update.set(false);
                    self.detach();
                    self.status
                        .set_text("Video access denied. Close the player and check your account.");
                    return;
                }
                self.media_error_with(classify_media_error(&error))
            }
            gst::MessageView::Eos(_) => {
                if self.last_frame.get() == 0 {
                    self.media_error_with(core::NativePlaybackFailure::MediaRead);
                    return;
                }
                if self.scrubbing.get() || self.seeking.get() || self.jump.get().is_some() {
                    return;
                }
                self.observe();
                let timeline = self.timeline.borrow();
                let early = crate::playback_state::ends_early(timeline.position, timeline.duration);
                drop(timeline);
                if early {
                    if !self.retry_media() {
                        self.media_error_with(core::NativePlaybackFailure::MediaRead);
                    }
                } else {
                    self.close("ended");
                }
            }
            gst::MessageView::Buffering(progress) => {
                let waiting = crate::media::waits(
                    self.buffering.get() || self.preroll.get() || self.seeking.get(),
                    progress.percent(),
                );
                if self.buffering.replace(waiting) != waiting
                    && !self.preroll.get()
                    && !self.scrubbing.get()
                    && !self.resume_after_seek.get()
                    && !self.paused.get()
                {
                    let _ = pipeline.set_state(if waiting {
                        gst::State::Paused
                    } else {
                        gst::State::Playing
                    });
                }
            }
            gst::MessageView::AsyncDone(_) if self.preroll.get() => {
                if !self.initial_seek.replace(true) {
                    let timeline = self.timeline.borrow();
                    let position = media_position(timeline.requested(), timeline.offset);
                    drop(timeline);
                    let Some(position) = position else {
                        self.media_error();
                        return;
                    };
                    if position > 0 {
                        if self.media().seek(position).is_err() {
                            self.media_error();
                        }
                        return;
                    }
                }
                self.preroll.set(false);
                let res = {
                    let _diagnostic = diagnostic_span("bus.playing.begin", "bus.playing.end");
                    pipeline
                        .set_state(pipeline_state(self.paused.get(), self.buffering.get()))
                        .is_err()
                };
                if res {
                    self.media_error();
                    return;
                }
            }
            gst::MessageView::StateChanged(state)
                if message
                    .src()
                    .is_some_and(|src| src == pipeline.upcast_ref::<gst::Object>()) =>
            {
                self.playing_state
                    .set(state.current() == gst::State::Playing);
            }
            _ => {}
        }
    }

    fn begin_seek(&self) {
        self.seeking.set(true);
        self.timing.reset(Instant::now());
    }

    fn refresh_video(&self) {
        if self.attached.get() && !self.preroll.get() {
            let frames = self
                .media()
                .confirmed_frames()
                .filter(|frames| *frames > self.last_frame.get());
            let held = !self.seeking.get()
                && self.last_frame.get() > 0
                && (self.paused.get() || self.scrubbing.get());
            self.timing.advance(Instant::now(), frames.is_some(), held);
            if let Some(frames) = frames {
                self.last_frame.set(frames);
                if !self.first_frame.replace(true) {
                    core::record_playback_first_frame(self.startup.elapsed().as_millis() as u64);
                }
                if self.seeking.replace(false) {
                    self.timeline.borrow_mut().confirm_seek();
                    self.observe();
                    if self.resume_after_seek.replace(false) {
                        self.resume_pipeline();
                    }
                    if !self.cancelling_seek.replace(false) && self.jump.get().is_none() {
                        self.send(Command::Report(Event::Seeked, self.observation()));
                    }
                }
            }
            if self.playing_state.get() && self.last_frame.get() > 0 && !self.started.replace(true)
            {
                self.send(Command::Report(Event::Started, self.observation()));
            }
        }
        let ready = self.ready();
        self.play.set_sensitive(self.can_pause());
        for button in &self.skips {
            button.set_sensitive(ready);
        }
        self.tracks.set_sensitive(ready && !self.seeking.get());
    }

    fn tick(self: &Rc<Self>) {
        self.observe();
        let ticks = self.ticks.get() + 1;
        self.ticks.set(ticks);
        if self.attached.get() {
            self.show_position();
        }
        self.tick_reports(ticks);
    }

    fn show_position(&self) {
        let timeline = self.timeline.borrow();
        let duration = timeline.duration.or_else(|| {
            let _diagnostic = diagnostic_span("query.duration.begin", "query.duration.end");
            self.media()
                .duration()
                .and_then(|d| crate::playback_state::logical_position(d, timeline.offset))
        });
        // A jump that has not started yet already shows where it leads.
        let shown = self
            .scrub
            .get()
            .target
            .or_else(|| self.jump.get().map(|v| v as u64))
            .unwrap_or(timeline.requested());
        let upper = duration.unwrap_or(timeline.position.max(timeline.offset + 1));
        drop(timeline);
        if duration.is_some() {
            self.timeline.borrow_mut().duration = duration;
        }
        self.seek
            .set_opacity(if duration.is_some() { 1. } else { 0. });
        let elapsed = clock(shown);
        self.elapsed.set_text(&elapsed);
        self.time.set_text(&duration.map(clock).unwrap_or_default());
        let spoken = match duration {
            Some(duration) => format!("{elapsed} / {}", clock(duration)),
            None => elapsed,
        };
        self.time
            .update_property(&[gtk::accessible::Property::Label(&spoken)]);
        self.seek
            .update_property(&[gtk::accessible::Property::ValueText(&spoken)]);
        self.seek.set_range(0.0, upper.max(1) as f64);
        self.seek.set_value(shown as f64);
        self.seek.set_sensitive(self.ready() && duration.is_some());
    }

    fn tick_reports(self: &Rc<Self>, ticks: u64) {
        self.refresh_numbers();
        if self.attached.get()
            && video_timeout(
                self.preroll.get() || self.last_frame.get() == 0,
                self.seeking.get(),
                self.paused.get() || self.scrubbing.get(),
                self.timing.watchdog.get().elapsed(),
            )
        {
            if self.direct_play() || !self.retry_media() {
                self.media_error_with(core::NativePlaybackFailure::MediaRead);
            }
            return;
        }
        self.fallback.set_sensitive(
            self.allow_update.get()
                && (self.ready() || self.denied.get())
                && !self.seeking.get()
                && !self.busy.get()
                && !self.retry_update.is_visible()
                && !self.fallback_used.get()
                && self.session.borrow().as_ref().is_some_and(|s| !blocked(s)),
        );
        if self.ready()
            && !self.reports.active.get()
            && !self.seeking.get()
            && self.jump.get().is_none()
            && let Some(event) = self.timing.report(
                Instant::now(),
                ticks,
                self.paused.get(),
                self.scrubbing.get(),
            )
        {
            // observe() freezes the logical position while preview seeks move the pipeline.
            self.send(Command::Report(event, self.observation()));
        }
    }

    pub fn seek_to(&self, value: f64) {
        if !self.ready() || !value.is_finite() || value < 0.0 {
            return;
        }
        if self.timeline.borrow().at_end(value.round() as u64) {
            self.close("ended");
            return;
        }
        if self.seeking.get() {
            self.jump.set(Some(value));
            return;
        }
        self.jump.set(None);
        let timeline = self.timeline.borrow();
        let logical = value.round() as u64;
        let action = timeline.seek(logical);
        drop(timeline);
        let Some(action) = action else { return };
        let media = match action {
            crate::playback_state::SeekAction::Native(media) => media,
            crate::playback_state::SeekAction::Gateway(target) => {
                if !self.allow_update.get() {
                    return;
                }
                let mut observation = self.observation();
                observation.position = target;
                self.denied.set(true);
                self.detach();
                self.timeline.borrow_mut().stage_seek(target);
                self.seeking.set(true);
                self.allow_update.set(false);
                self.send(Command::Update(self.change(None), observation));
                return;
            }
        };
        if media > gst::ClockTime::MAX.mseconds() {
            return;
        }
        self.begin_seek();
        self.timeline.borrow_mut().stage_seek(logical);
        self.show_position();
        if self.media().seek(media).is_err() {
            self.media_error();
        }
    }

    fn render_tracks(self: &Rc<Self>, session: &core::PlaybackSession) {
        let focus = self.tracks.root().and_then(|root| root.focus());
        let focused = focus
            .as_ref()
            .filter(|widget| widget.is_ancestor(&self.tracks));
        let selected_label = focused
            .and_then(|widget| widget.downcast_ref::<gtk::Button>())
            .and_then(|button| button.label());
        let expanded = self
            .tracks
            .last_child()
            .and_downcast::<gtk::Expander>()
            .is_some_and(|info| info.is_expanded());
        crate::home::clear(&self.tracks);
        self.render_quality(session);
        let local = self.local_audio.borrow().clone();
        for (kind, title) in [
            (core::PlaybackTrackKind::Audio, "Audio"),
            (core::PlaybackTrackKind::Subtitle, "Subtitles"),
        ] {
            self.tracks.append(&crate::home::label(title, "muted"));
            if kind == core::PlaybackTrackKind::Subtitle {
                let selected = !session
                    .tracks
                    .iter()
                    .any(|track| track.kind == core::PlaybackTrackKind::Subtitle && track.selected);
                let off = menu_button(if selected { "Off · selected" } else { "Off" });
                off.set_widget_name("subtitle-off");
                if selected {
                    off.add_css_class("track-selected");
                }
                off.set_sensitive(!self.denied.get());
                let weak = Rc::downgrade(self);
                off.connect_clicked(move |_| {
                    if let Some(p) = weak.upgrade() {
                        p.update(core::PlaybackTrackChoices {
                            subtitles_off: true,
                            ..Default::default()
                        });
                    }
                });
                self.tracks.append(&off);
            }
            for track in session.tracks.iter().filter(|t| t.kind == kind) {
                let audio = kind == core::PlaybackTrackKind::Audio;
                let selected = match &local {
                    Some(id) if audio => *id == track.id,
                    _ => track.selected,
                };
                let mode = match track.subtitle_mode {
                    Some(core::PlaybackSubtitleMode::BurnIn) => " · shown in video",
                    Some(core::PlaybackSubtitleMode::Webvtt) => " · separate subtitles",
                    _ => "",
                };
                let button = menu_button(&format!(
                    "{}{}{}",
                    track.display_name,
                    mode,
                    if selected { " · selected" } else { "" }
                ));
                if selected {
                    button.add_css_class("track-selected");
                }
                button.set_sensitive(
                    track.available && !selected && !blocked(session) && !self.denied.get(),
                );
                let id = track.id.clone();
                let weak = Rc::downgrade(self);
                button.connect_clicked(move |_| {
                    if let Some(p) = weak.upgrade() {
                        if audio && p.switch_embedded_audio(&id) {
                            return;
                        }
                        p.update(core::PlaybackTrackChoices {
                            audio_track_id: audio.then(|| id.clone()),
                            subtitle_track_id: (!audio).then(|| id.clone()),
                            subtitles_off: false,
                        });
                    }
                });
                self.tracks.append(&button);
            }
        }
        let info = gtk::Expander::builder().label("Playback status").build();
        info.set_expanded(expanded);
        let progress = match session.report_outcome {
            core::PlaybackReportOutcome::NotSent => "Watch history sync runs in the background.",
            core::PlaybackReportOutcome::Confirmed if !self.denied.get() => "Progress saved.",
            core::PlaybackReportOutcome::Pending => "Waiting to confirm saved progress.",
            _ => "Couldn’t confirm whether progress was saved.",
        };
        info.set_child(Some(&crate::home::label(progress, "muted")));
        self.tracks.append(&info);
        if focused.is_some() {
            let mut child = self.tracks.first_child();
            while let Some(widget) = child {
                if let Some(button) = widget.downcast_ref::<gtk::Button>()
                    && button.label() == selected_label
                    && button.grab_focus()
                {
                    return;
                }
                child = widget.next_sibling();
            }
            info.grab_focus();
        }
    }

    fn render_quality(self: &Rc<Self>, session: &core::PlaybackSession) {
        use core::PlaybackQuality as Quality;
        self.tracks.append(&crate::home::label("Quality", "muted"));
        let offered = session
            .transport
            .as_ref()
            .is_some_and(|transport| transport.quality.is_some());
        if !offered {
            let text = "This server doesn’t offer a choice yet.";
            self.tracks.append(&crate::home::label(text, "note"));
            return;
        }
        let height = session.transport.as_ref().and_then(|t| t.source_height);
        for quality in [
            Quality::Auto,
            Quality::Original,
            Quality::UltraHd,
            Quality::FullHd,
            Quality::Hd,
        ] {
            let selected = *self.quality.borrow() == quality;
            let size = match quality {
                Quality::UltraHd => 1440,
                Quality::FullHd => 720,
                _ => 0,
            };
            // A larger picture than the original only costs the server work.
            if !selected && height.is_some_and(|height| height <= size) {
                continue;
            }
            let button = menu_button(&format!(
                "{}{}",
                quality_name(&quality),
                if selected { " · selected" } else { "" }
            ));
            if selected {
                button.add_css_class("track-selected");
            }
            button.set_sensitive(!selected && !blocked(session) && !self.denied.get());
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.change_quality(quality.clone());
                }
            });
            self.tracks.append(&button);
        }
    }

    fn change_quality(&self, quality: core::PlaybackQuality) {
        if !self.ready() || self.seeking.get() || !self.allow_update.get() {
            return;
        }
        QUALITY.set(quality.clone());
        self.quality.replace(quality);
        self.update(core::PlaybackTrackChoices::default());
    }

    /// Switches audio without the server when the original file carries the track.
    fn switch_embedded_audio(self: &Rc<Self>, id: &str) -> bool {
        if !self.direct_play() || !self.ready() || self.seeking.get() {
            return false;
        }
        let session = self.session.borrow().clone();
        let Some(session) = session else { return false };
        let count = session
            .tracks
            .iter()
            .filter(|track| track.kind == core::PlaybackTrackKind::Audio)
            .count();
        let Some(index) = audio_ordinal(&session.tracks, Some(id))
            .filter(|_| count == self.media().audio_streams())
        else {
            return false;
        };
        self.local_audio.replace(Some(id.into()));
        self.media().select_audio(index);
        // Queued sound of the old track would play for seconds without a flush.
        let position = self.media().position().unwrap_or(0);
        self.begin_seek();
        if self.media().seek(position).is_err() {
            self.media_error();
            return true;
        }
        self.render_tracks(&session);
        true
    }

    /// A change that keeps the asked quality and any locally chosen audio.
    fn change(&self, choices: Option<core::PlaybackTrackChoices>) -> Change {
        let mut choices = choices;
        if let Some(id) = self.local_audio.borrow().clone() {
            choices
                .get_or_insert_default()
                .audio_track_id
                .get_or_insert(id);
        }
        Change {
            choices,
            fallback: false,
            quality: Some(self.quality.borrow().clone()),
        }
    }

    fn update(&self, choices: core::PlaybackTrackChoices) {
        if !self.ready() || self.seeking.get() {
            return;
        }
        self.request(self.change(Some(choices)));
    }

    /// Asks once for the server's widely playable conversion, from the same position.
    fn recover(&self) {
        if self.busy.get() {
            return;
        }
        self.recovering.set(false);
        let quality = converted_quality(&self.quality.borrow());
        self.quality.replace(quality);
        self.request(Change {
            fallback: true,
            ..self.change(None)
        });
    }

    fn request(&self, change: Change) {
        if self.busy.get()
            || !self.allow_update.get()
            || self.closed.get()
            || self.session.borrow().as_ref().is_none_or(blocked)
            || (change.fallback && self.fallback_used.get())
        {
            return;
        }
        self.observe();
        let observation = self.observation();
        self.detach();
        if change.fallback {
            self.fallback_used.set(true);
        }
        self.allow_update.set(false);
        self.send(Command::Update(change, observation));
    }

    fn retry_media(self: &Rc<Self>) -> bool {
        if self.reloaded.get() || !self.allow_update.get() || self.denied.get() || self.closed.get()
        {
            return false;
        }
        let Some(session) = self.session.borrow().clone().filter(|s| !blocked(s)) else {
            return false;
        };
        self.observe();
        if self.denied.get() {
            return false;
        }
        self.reloaded.set(true);
        self.seeking.set(false);
        self.detach();
        self.stage.announce(
            "Video interrupted. Reconnecting.",
            gtk::AccessibleAnnouncementPriority::Medium,
        );
        // Reuse the current authorized transport while history is in flight.
        self.busy.get() || self.attach(&session).is_ok()
    }

    fn media_error(&self) {
        self.media_error_with(core::NativePlaybackFailure::Pipeline);
    }

    fn media_error_with(&self, reason: core::NativePlaybackFailure) {
        if !self.denied.get() {
            let stage = if self.first_frame.get() {
                core::NativePlaybackStage::AfterFirstFrame
            } else {
                core::NativePlaybackStage::BeforeFirstFrame
            };
            core::record_native_playback_failure(stage, reason);
        }
        self.observe();
        let original = self
            .session
            .borrow()
            .as_ref()
            .and_then(|session| session.transport.as_ref())
            .is_some_and(|transport| {
                transport.method != core::PlaybackMethod::Transcode || transport.quality.is_none()
            });
        if original
            && self.revision.get() != 0
            && !self.denied.get()
            && !self.fallback_used.get()
            && (self.allow_update.get() || self.busy.get())
        {
            self.detach();
            self.seeking.set(false);
            self.recovering.set(true);
            self.stage.announce(
                "The original didn’t play. Trying another format.",
                gtk::AccessibleAnnouncementPriority::Medium,
            );
            self.recover();
            return;
        }
        self.failed_during_report
            .set(self.busy.get() || self.reports.active.get());
        self.denied.set(true);
        self.seeking.set(false);
        self.detach();
        self.status
            .set_text(if self.allow_update.get() && !self.fallback_used.get() {
                "Couldn’t play the video. Try a compatible format in playback settings."
            } else {
                "Couldn’t play the video. Close the player and try again."
            });
    }

    pub fn close(&self, reason: &str) {
        if self.closed.replace(true) {
            if reason != "ended" {
                self.leave();
            }
            return;
        }
        self.reports.finish(false);
        if let Some(timer) = self.presentation_timer.borrow_mut().take() {
            timer.remove();
        }
        if let Some(timer) = self.tick_timer.borrow_mut().take() {
            timer.remove();
        }
        self.menu.popdown();
        self.observe();
        let ended = reason == "ended";
        if ended {
            self.timeline.borrow_mut().finish();
        }
        self.timeline.borrow_mut().freeze();
        let position = (self.revision.get() != 0).then(|| self.timeline.borrow().position);
        self.detach();
        self.session.borrow_mut().take();
        let commands = self.commands.clone();
        let reason = reason.to_owned();
        crate::backend::runtime().spawn(async move {
            let _ = commands.send(Command::Stop(position, reason)).await;
        });
        (self.on_close)("Playback stopped. Checking saved progress…");
        if ended && let Some(next) = &self.next {
            next.wait(self);
        } else {
            self.leave();
        }
    }

    pub fn replace_return_focus(&self, old: &gtk::Widget, primary: &gtk::Widget) {
        if let Some(target) = &self.previous_focus
            && target
                .upgrade()
                .is_some_and(|widget| widget.is_ancestor(old))
        {
            target.set(Some(primary));
        }
    }

    fn leave(&self) {
        if let Some(next) = &self.next {
            next.cancel();
        }
        if let Some(window) = self.window.upgrade() {
            for signal in self.window_signals.borrow_mut().drain(..) {
                window.disconnect(signal);
            }
        }
        if let Some(pages) = self.stage.parent().and_downcast::<gtk::Stack>() {
            pages.set_visible_child_name("catalog");
            pages.remove(&self.stage);
            if let Some(window) = self.window.upgrade() {
                window.set_title(self.previous_title.as_deref());
                window.reset_property(gtk::AccessibleProperty::Description);
                if self.was_fullscreen {
                    window.fullscreen();
                } else {
                    window.unfullscreen();
                }
            }
            if let Some(focus) = self
                .previous_focus
                .as_ref()
                .and_then(|focus| focus.upgrade())
            {
                focus.grab_focus();
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.close("player_disposed");
        self.watch.borrow_mut().take();
    }
}
