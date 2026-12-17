//! The one thread that talks to the camera over USB.
//!
//! Every camera operation is queued here, so two clicks can never interleave
//! on the wire. Between requests the thread polls the camera's settings (a
//! few kilobytes, never an image) so changes made on the camera itself show
//! up in the window.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alphacontrol_core::advice::{self, Facts, Notice};
use alphacontrol_core::props::{self, code, Group};
use alphacontrol_core::{describe, Error, PropertyView, SonyCamera};

use crate::store::{Preset, PresetValue, PRESET_KEYS};

/// Something the window should tell the user, or act on.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Info(String),
    Error(String),
    PresetCaptured(Preset),
    /// A diagnostics report, ready for the clipboard.
    Report(String),
    /// A connect-apply-disconnect session ended; this is how the camera
    /// stood at the end of it.
    SessionDone(Box<Snapshot>),
    /// Bluetooth paired and connected to this camera.
    BluetoothPaired {
        address: u64,
        name: String,
    },
}

/// A camera setting as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub view: PropertyView,
    /// Why the camera will not take a change right now, when it will not.
    pub locked: Option<String>,
}

/// Everything the window needs to draw the camera.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub connected: bool,
    pub demo: bool,
    pub model: String,
    pub link: String,
    pub properties: Vec<Prop>,
    /// Codes of the buttons this camera has.
    pub controls: Vec<u16>,
    /// The shooting mode in words, e.g. "Movie (M)".
    pub mode: String,
    pub notices: Vec<Notice>,
    /// What stops zoom over USB; None when it works.
    pub zoom_problem: Option<String>,
    /// Why we are not connected, when there is something useful to say.
    pub error: Option<String>,
}

impl Snapshot {
    pub fn prop(&self, code: u16) -> Option<&Prop> {
        self.properties.iter().find(|p| p.view.code == code)
    }

    pub fn value(&self, code: u16) -> Option<i64> {
        self.prop(code).and_then(|p| p.view.value)
    }

    pub fn has_control(&self, code: u16) -> bool {
        self.controls.contains(&code)
    }

    pub fn usb_zoom(&self) -> bool {
        self.connected && self.zoom_problem.is_none()
    }
}

pub enum Command {
    Connect(Option<String>),
    Disconnect,
    Set {
        code: u16,
        value: i64,
    },
    Nudge {
        code: u16,
        notches: i8,
    },
    Button {
        code: u16,
        down: bool,
    },
    Click(u16),
    ToggleMovie,
    Capture {
        dir: PathBuf,
    },
    FocusNudge(i8),
    /// Drive the zoom: +1 tele, -1 wide, 0 stop. Repeat while held; the
    /// zoom stops by itself when the repeats stop coming.
    Zoom(i8),
    CapturePreset(String),
    ApplyPreset(Preset),
    Report,
    /// Apply on demand: connect, run these, read the settings back and let
    /// go of the camera again. With the camera already connected it just
    /// runs them.
    Session(Vec<Command>),
    Configure {
        auto_connect: bool,
        poll: Duration,
    },
}

pub struct Worker {
    tx: mpsc::Sender<Command>,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl Worker {
    /// Start the camera thread. `changed` is called after each new snapshot
    /// or note, to wake the window.
    pub fn start(
        auto_connect: bool,
        poll: Duration,
        demo_id: Option<String>,
        notes: mpsc::Sender<Note>,
        changed: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let mut state = State {
            camera: None,
            demo_id,
            auto_connect,
            poll,
            paused: false,
            last_attempt: None,
            next_poll: Instant::now(),
            zoom_until: None,
            zoom_direction: 0,
            error: None,
            snapshot: snapshot.clone(),
            notes,
            changed: Box::new(changed),
        };
        std::thread::Builder::new()
            .name("camera".into())
            .spawn(move || state.run(rx))
            .expect("the camera thread starts");
        Self { tx, snapshot }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
}

struct State {
    camera: Option<SonyCamera>,
    /// Connect to this simulated camera instead of looking for a real one.
    demo_id: Option<String>,
    auto_connect: bool,
    poll: Duration,
    /// The user disconnected on purpose: do not reconnect behind their back.
    paused: bool,
    last_attempt: Option<Instant>,
    next_poll: Instant,
    /// A zoom is running and stops at this time unless renewed.
    zoom_until: Option<Instant>,
    zoom_direction: i8,
    error: Option<String>,
    snapshot: Arc<Mutex<Snapshot>>,
    notes: mpsc::Sender<Note>,
    changed: Box<dyn Fn() + Send>,
}

const RETRY_EVERY: Duration = Duration::from_secs(2);
/// How long a zoom keeps running after the last "still held" message.
const ZOOM_HOLD: Duration = Duration::from_millis(700);
const NOT_CONNECTED: &str = "No camera is connected over USB.";

/// Buttons the window may press, when the camera has them.
pub const BUTTONS: &[u16] = &[
    code::SHUTTER_HALF,
    code::SHUTTER_FULL,
    code::MOVIE_BUTTON,
    code::AEL_BUTTON,
    code::FEL_BUTTON,
    code::AWBL_BUTTON,
    code::AF_MF_HOLD,
    code::FOCUS_NEAR_FAR,
    code::ZOOM_OPERATION,
];

impl State {
    fn run(&mut self, rx: mpsc::Receiver<Command>) {
        self.publish();
        loop {
            let now = Instant::now();
            let mut wake = if self.camera.is_some() {
                self.next_poll
            } else {
                now + Duration::from_millis(500)
            };
            if let Some(until) = self.zoom_until {
                wake = wake.min(until);
            }
            match rx.recv_timeout(wake.saturating_duration_since(now)) {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.housekeeping();
        }
        self.stop_zoom();
    }

    fn housekeeping(&mut self) {
        let now = Instant::now();
        if self.zoom_until.is_some_and(|until| now >= until) {
            self.stop_zoom();
        }
        if self.camera.is_some() {
            if now >= self.next_poll {
                let _ = self.with_camera(|c| c.refresh().map(|_| ()));
            }
        } else if self.auto_connect
            && !self.paused
            && self.last_attempt.is_none_or(|t| t.elapsed() >= RETRY_EVERY)
        {
            let _ = self.connect(None);
        }
    }

    fn stop_zoom(&mut self) {
        if self.zoom_until.take().is_some() {
            self.zoom_direction = 0;
            if let Some(camera) = self.camera.as_mut() {
                let _ = camera.zoom(0);
            }
        }
    }

    fn connect(&mut self, id: Option<String>) -> Result<(), String> {
        self.camera = None;
        self.last_attempt = Some(Instant::now());
        let opened = match id.or_else(|| self.demo_id.clone()) {
            Some(id) => alphacontrol_core::open(&id),
            None => alphacontrol_core::open_first(),
        };
        let result = match opened {
            Ok(mut camera) => {
                log::info!("connected to {} ({})", camera.info().model, camera.link());
                if self.demo_id.is_some() {
                    camera.timing = alphacontrol_core::sony::Timing::instant();
                }
                self.camera = Some(camera);
                self.error = None;
                Ok(())
            }
            Err(e) => {
                // "Nothing plugged in" is the normal resting state, not an
                // error worth showing.
                self.error = (!matches!(e, Error::NoDevice)).then(|| e.to_string());
                Err(e.to_string())
            }
        };
        self.publish();
        result
    }

    /// Run a camera operation, publish the result, and drop the connection
    /// if the link turned out to be gone.
    fn with_camera<T>(
        &mut self,
        operation: impl FnOnce(&mut SonyCamera) -> alphacontrol_core::Result<T>,
    ) -> Result<T, String> {
        let Some(camera) = self.camera.as_mut() else {
            return Err(NOT_CONNECTED.into());
        };
        let result = operation(camera);
        self.next_poll = Instant::now() + self.poll;
        if let Err(e) = &result {
            if e.is_disconnect() {
                log::warn!("lost the camera: {e}");
                self.camera = None;
                self.zoom_until = None;
                self.error = Some(e.to_string());
                // Give the camera a moment before trying again.
                self.last_attempt = Some(Instant::now());
            }
        }
        self.publish();
        result.map_err(|e| e.to_string())
    }

    fn note(&self, note: Note) {
        let _ = self.notes.send(note);
        (self.changed)();
    }

    /// Report a failed action to the user.
    fn tell<T>(&self, result: Result<T, String>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(message) => {
                self.note(Note::Error(message));
                None
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Connect(id) => {
                self.paused = false;
                let result = self.connect(id);
                self.tell(result);
            }
            Command::Disconnect => {
                self.stop_zoom();
                self.camera = None;
                self.paused = true;
                self.error = None;
                self.publish();
            }
            Command::Set { code, value } => {
                let result = self.with_camera(|c| {
                    let outcome = c.set(code, value)?;
                    Ok((outcome.reached, text_of(c, code)))
                });
                if let Some((false, text)) = self.tell(result) {
                    let name = props::lookup(code).map(|m| m.name).unwrap_or("The setting");
                    self.note(Note::Info(format!(
                        "{name} stopped at {text}: the camera would not go further."
                    )));
                }
            }
            Command::Nudge { code, notches } => {
                let result = self.with_camera(|c| c.nudge(code, notches).map(|_| ()));
                self.tell(result);
            }
            Command::Button { code, down } => {
                let result = self.with_camera(|c| {
                    require_button(code)?;
                    if down {
                        c.press(code)?;
                    } else {
                        c.release(code)?;
                    }
                    c.refresh().map(|_| ())
                });
                self.tell(result);
            }
            Command::Click(code) => {
                let result = self.with_camera(|c| {
                    require_button(code)?;
                    c.click(code)?;
                    c.refresh().map(|_| ())
                });
                self.tell(result);
            }
            Command::ToggleMovie => {
                let result = self.with_camera(|c| c.toggle_movie());
                self.tell(result);
            }
            Command::Capture { dir } => {
                let result = self.with_camera(|c| {
                    let saved = c.capture_still(&dir)?;
                    c.refresh()?;
                    Ok(saved)
                });
                if let Some(saved) = self.tell(result) {
                    self.note(Note::Info(match saved.as_slice() {
                        [] => "Photo taken (saved on the camera's card).".into(),
                        [one] => format!("Photo saved to {}", one.display()),
                        many => format!("{} photos saved to {}", many.len(), dir.display()),
                    }));
                }
            }
            Command::FocusNudge(amount) => {
                let result = self.with_camera(|c| c.focus_nudge(amount));
                self.tell(result);
            }
            Command::Zoom(0) => self.stop_zoom(),
            Command::Zoom(direction) => {
                if self.zoom_direction != direction {
                    let result = self.with_camera(|c| c.zoom(direction));
                    if self.tell(result).is_none() {
                        return;
                    }
                    self.zoom_direction = direction;
                }
                self.zoom_until = Some(Instant::now() + ZOOM_HOLD);
            }
            Command::CapturePreset(name) => {
                let result = self.with_camera(|c| {
                    c.refresh()?;
                    Ok(capture_preset(c, name))
                });
                if let Some(preset) = self.tell(result) {
                    self.note(Note::PresetCaptured(preset));
                }
            }
            Command::ApplyPreset(preset) => {
                let result = self.with_camera(|c| apply_preset(c, &preset));
                if let Some(misses) = self.tell(result) {
                    self.note(Note::Info(if misses.is_empty() {
                        format!("Preset \"{}\" applied.", preset.name)
                    } else {
                        format!(
                            "Preset \"{}\" applied, except: {}.",
                            preset.name,
                            misses.join("; ")
                        )
                    }));
                }
            }
            Command::Report => {
                let report = match self.camera.as_mut() {
                    Some(camera) => report(camera),
                    None => format!(
                        "AlphaControl {}\nNo camera connected over USB.\nLast error: {}\n\n{}",
                        env!("CARGO_PKG_VERSION"),
                        self.error.as_deref().unwrap_or("none"),
                        alphacontrol_core::diagnose()
                    ),
                };
                self.note(Note::Report(report));
            }
            Command::Session(commands) => {
                let was_connected = self.camera.is_some();
                if !was_connected {
                    let result = self.connect(None);
                    if self.tell(result).is_none() {
                        self.paused = true;
                        return;
                    }
                }
                for command in commands {
                    if self.camera.is_none() {
                        break;
                    }
                    self.handle(command);
                }
                if was_connected {
                    return;
                }
                let _ = self.with_camera(|c| c.refresh().map(|_| ()));
                if let Some(camera) = &self.camera {
                    let last = snapshot_of(camera, self.demo_id.is_some());
                    self.note(Note::SessionDone(Box::new(last)));
                }
                self.stop_zoom();
                self.camera = None;
                self.paused = true;
                self.error = None;
                self.publish();
            }
            Command::Configure { auto_connect, poll } => {
                self.auto_connect = auto_connect;
                self.poll = poll;
            }
        }
    }

    fn publish(&mut self) {
        let next = match &self.camera {
            Some(camera) => snapshot_of(camera, self.demo_id.is_some()),
            None => Snapshot {
                demo: self.demo_id.is_some(),
                error: self.error.clone(),
                ..Snapshot::default()
            },
        };
        let mut current = self.snapshot.lock().unwrap();
        if *current != next {
            *current = next;
            drop(current);
            (self.changed)();
        }
    }
}

fn require_button(code: u16) -> alphacontrol_core::Result<()> {
    if BUTTONS.contains(&code) {
        Ok(())
    } else {
        Err(Error::Unsupported(format!(
            "0x{code:04X} is not a button AlphaControl presses"
        )))
    }
}

fn text_of(camera: &SonyCamera, code: u16) -> String {
    camera
        .prop(code)
        .map(|p| describe(p, camera.protocol()).text)
        .unwrap_or_default()
}

fn snapshot_of(camera: &SonyCamera, demo: bool) -> Snapshot {
    let facts = Facts(camera.props());
    let properties = camera
        .props()
        .iter()
        .map(|p| describe(p, camera.protocol()))
        .filter(|v| v.group != Group::Control)
        .map(|view| Prop {
            locked: (view.writable && !view.enabled).then(|| advice::why_locked(view.code, facts)),
            view,
        })
        .collect();
    Snapshot {
        connected: true,
        demo,
        model: camera.info().model.clone(),
        link: camera.link(),
        properties,
        controls: BUTTONS
            .iter()
            .copied()
            .filter(|&c| camera.has_control(c))
            .collect(),
        mode: facts.mode().map(|m| m.name).unwrap_or_default(),
        notices: advice::notices(facts),
        zoom_problem: advice::usb_zoom_problem(camera.has_control(code::ZOOM_OPERATION), facts),
        error: None,
    }
}

/// Remember the current value of every preset-worthy setting that can be
/// changed right now.
fn capture_preset(camera: &SonyCamera, name: String) -> Preset {
    let values = PRESET_KEYS
        .iter()
        .filter_map(|key| props::lookup_key(key))
        .filter_map(|meta| camera.prop(meta.code))
        .map(|p| describe(p, camera.protocol()))
        .filter(|v| v.enabled)
        .filter_map(|v| {
            Some(PresetValue {
                value: v.value?,
                key: v.key,
                label: v.text,
            })
        })
        .collect();
    Preset { name, values }
}

/// Apply a preset setting by setting. Returns a note for each setting that
/// did not take; a setting the camera refuses does not stop the rest.
fn apply_preset(
    camera: &mut SonyCamera,
    preset: &Preset,
) -> alphacontrol_core::Result<Vec<String>> {
    let mut notes = Vec::new();
    for key in PRESET_KEYS {
        let Some(wanted) = preset.values.iter().find(|v| v.key == *key) else {
            continue;
        };
        let Some(meta) = props::lookup_key(key) else {
            continue;
        };
        match camera.set(meta.code, wanted.value) {
            Ok(outcome) if outcome.reached => {}
            Ok(_) => notes.push(format!(
                "{} stopped at {} instead of {}",
                meta.name,
                text_of(camera, meta.code),
                wanted.label
            )),
            Err(e) if e.is_disconnect() => return Err(e),
            Err(e) => notes.push(format!("{} was skipped ({e})", meta.name)),
        }
    }
    Ok(notes)
}

/// Everything about the camera that helps to debug a problem, as text.
fn report(camera: &mut SonyCamera) -> String {
    use std::fmt::Write;
    let _ = camera.refresh();
    let mut out = String::new();
    let info = camera.info();
    let _ = writeln!(out, "AlphaControl {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out, "Camera: {} {}", info.manufacturer, info.model);
    let _ = writeln!(out, "Firmware: {}", info.device_version);
    let _ = writeln!(out, "Link: {}", camera.link());
    let _ = writeln!(out, "Sony protocol: {}", camera.protocol());
    let controls: Vec<String> = (0xD2C0..=0xD2FFu16)
        .filter(|&c| camera.has_control(c))
        .map(|c| format!("{c:04X}"))
        .collect();
    let _ = writeln!(out, "Controls: {}", controls.join(" "));
    let _ = writeln!(out, "\ncode  type  get/set enabled  value  (form)  name");
    for p in camera.props() {
        let view = describe(p, camera.protocol());
        let _ = writeln!(
            out,
            "{:04X}  {:04X}  {:02X} {:02X}  {:?} = {}  {:?}  {}",
            p.code, p.datatype, p.get_set, p.is_enabled, p.current, view.text, p.form, view.name
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alphacontrol_core::sony::Timing;
    use alphacontrol_core::DEMO_ID;

    fn demo_camera() -> SonyCamera {
        let mut camera = alphacontrol_core::open(DEMO_ID).unwrap();
        camera.timing = Timing::instant();
        camera
    }

    #[test]
    fn a_session_connects_applies_reports_and_lets_go() {
        let (notes_tx, notes) = mpsc::channel();
        let worker = Worker::start(
            false,
            Duration::from_secs(1),
            Some(DEMO_ID.into()),
            notes_tx,
            || {},
        );
        worker.send(Command::Session(vec![Command::Set {
            code: code::ISO,
            value: 800,
        }]));
        let last = loop {
            match notes.recv_timeout(Duration::from_secs(10)).unwrap() {
                Note::SessionDone(last) => break last,
                Note::Error(e) => panic!("{e}"),
                _ => {}
            }
        };
        assert_eq!(last.prop(code::ISO).unwrap().view.text, "800");
        assert!(last.connected, "the report describes the camera as it was");
        // The camera has been let go of, and stays that way.
        std::thread::sleep(Duration::from_millis(700));
        assert!(!worker.snapshot().connected);
    }

    #[test]
    fn a_preset_round_trips_through_the_camera() {
        let mut camera = demo_camera();
        camera.set(code::ISO, 800).unwrap();
        camera
            .set(code::SHUTTER_SPEED, props::shutter_raw(1, 100))
            .unwrap();
        camera.set(code::WHITE_BALANCE, 0x8012).unwrap();
        camera.set(code::COLOR_TEMP, 4300).unwrap();
        let preset = capture_preset(&camera, "Desk".into());
        let label = |key: &str| {
            preset
                .values
                .iter()
                .find(|v| v.key == key)
                .map(|v| v.label.as_str())
        };
        assert_eq!(label("iso"), Some("800"));
        assert_eq!(label("shutter"), Some("1/100"));
        assert_eq!(label("colortemp"), Some("4300 K"));

        // A fresh camera, then bring the preset back.
        let mut camera = demo_camera();
        assert_eq!(
            apply_preset(&mut camera, &preset).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(text_of(&camera, code::ISO), "800");
        assert_eq!(text_of(&camera, code::SHUTTER_SPEED), "1/100");
        assert_eq!(text_of(&camera, code::WHITE_BALANCE), "Colour temperature");
        assert_eq!(text_of(&camera, code::COLOR_TEMP), "4300 K");
    }

    #[test]
    fn a_preset_skips_locked_settings_and_reports_misses() {
        let camera = demo_camera();
        // White balance is automatic, so colour temperature is locked and
        // must not be saved as "--".
        let preset = capture_preset(&camera, "Auto".into());
        assert!(preset.values.iter().all(|v| v.key != "colortemp"));

        let mut camera = demo_camera();
        let impossible = Preset {
            name: "Too much".into(),
            values: vec![
                PresetValue {
                    key: "fnumber".into(),
                    value: 3200,
                    label: "f/32".into(),
                },
                PresetValue {
                    key: "iso".into(),
                    value: 400,
                    label: "400".into(),
                },
            ],
        };
        let notes = apply_preset(&mut camera, &impossible).unwrap();
        assert_eq!(notes, vec!["Aperture stopped at f/22 instead of f/32"]);
        // The setting after the failed one was still applied.
        assert_eq!(text_of(&camera, code::ISO), "400");
    }

    #[test]
    fn locked_settings_carry_their_reason() {
        let camera = demo_camera();
        let snapshot = snapshot_of(&camera, true);
        assert_eq!(snapshot.mode, "Movie (M)");
        let kelvin = snapshot.prop(code::COLOR_TEMP).unwrap();
        assert!(kelvin
            .locked
            .as_deref()
            .unwrap()
            .contains("Colour temperature"));
        assert_eq!(snapshot.prop(code::ISO).unwrap().locked, None);
        // The a6100 cannot zoom over USB, and says so.
        assert!(!snapshot.usb_zoom());
        assert!(snapshot.zoom_problem.unwrap().contains("no zoom command"));
    }

    fn wait_for(worker: &Worker, done: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let start = Instant::now();
        loop {
            let snapshot = worker.snapshot();
            if done(&snapshot) {
                return snapshot;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_worker_serves_the_demo_camera() {
        let (notes_tx, notes) = mpsc::channel();
        let worker = Worker::start(
            false,
            Duration::from_millis(50),
            Some(DEMO_ID.into()),
            notes_tx,
            || {},
        );
        assert!(!worker.snapshot().connected);
        worker.send(Command::ToggleMovie);
        assert_eq!(
            notes.recv_timeout(Duration::from_secs(5)).unwrap(),
            Note::Error(NOT_CONNECTED.into())
        );

        worker.send(Command::Connect(None));
        let snapshot = wait_for(&worker, |s| s.connected);
        assert!(snapshot.demo);
        assert_eq!(snapshot.model, "ILCE-6100");
        assert!(snapshot.has_control(code::MOVIE_BUTTON));
        assert!(snapshot
            .properties
            .iter()
            .all(|p| p.view.group != Group::Control));

        worker.send(Command::Set {
            code: code::DRO,
            value: 0x13,
        });
        wait_for(&worker, |s| s.value(code::DRO) == Some(0x13));

        worker.send(Command::ToggleMovie);
        wait_for(&worker, |s| s.value(code::MOVIE_STATE) == Some(1));

        // Keys that are not on our list are refused.
        worker.send(Command::Click(code::KEY_UP));
        assert!(matches!(
            notes.recv_timeout(Duration::from_secs(5)).unwrap(),
            Note::Error(_)
        ));

        worker.send(Command::Disconnect);
        wait_for(&worker, |s| !s.connected);
    }

    #[test]
    fn a_held_zoom_stops_by_itself() {
        let (notes_tx, _notes) = mpsc::channel();
        let worker = Worker::start(
            false,
            Duration::from_millis(30),
            Some(alphacontrol_core::DEMO_ZOOM_ID.into()),
            notes_tx,
            || {},
        );
        worker.send(Command::Connect(None));
        let snapshot = wait_for(&worker, |s| s.connected);
        assert!(snapshot.usb_zoom());
        assert_eq!(snapshot.value(code::ZOOM_SCALE), Some(1000));

        // One "held" message and then silence, as if the window froze.
        worker.send(Command::Zoom(1));
        wait_for(&worker, |s| s.value(code::ZOOM_SCALE) > Some(1000));
        std::thread::sleep(ZOOM_HOLD + Duration::from_millis(300));
        let stopped_at = worker.snapshot().value(code::ZOOM_SCALE);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(worker.snapshot().value(code::ZOOM_SCALE), stopped_at);
        assert!(stopped_at < Some(4000), "it stopped before the end");
    }
}
