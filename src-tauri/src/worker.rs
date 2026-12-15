//! The one thread that talks to the camera.
//!
//! Every camera operation is queued here, so two clicks can never interleave
//! on the wire. Between requests the thread polls the camera's settings (a
//! few kilobytes, never an image) so changes made on the camera itself show
//! up in the window.

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alphacontrol_core::props::{self, code, Group};
use alphacontrol_core::{describe, Error, PropertyView, SonyCamera, DEMO_ID};
use serde::Serialize;
use tokio::sync::oneshot;

use crate::store::{Preset, PresetValue, PRESET_KEYS};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Disconnected,
    Connected,
}

/// Everything the window needs to draw itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub status: Status,
    pub demo: bool,
    pub model: String,
    pub link: String,
    pub properties: Vec<PropertyView>,
    /// Keys of the buttons this camera has.
    pub controls: Vec<String>,
    /// Why we are not connected, when there is something useful to say.
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetResult {
    pub reached: bool,
    /// Where the setting ended up, as text.
    pub text: String,
}

type Reply<T> = oneshot::Sender<Result<T, String>>;

pub enum Command {
    Connect(Option<String>, Reply<()>),
    Disconnect(Reply<()>),
    Set {
        code: u16,
        value: i64,
        reply: Reply<SetResult>,
    },
    Nudge {
        code: u16,
        notches: i8,
        reply: Reply<SetResult>,
    },
    Button {
        key: String,
        down: bool,
        reply: Reply<()>,
    },
    ToggleMovie(Reply<bool>),
    Capture {
        dir: PathBuf,
        reply: Reply<Vec<String>>,
    },
    FocusNudge {
        amount: i8,
        reply: Reply<()>,
    },
    CapturePreset {
        name: String,
        reply: Reply<Preset>,
    },
    ApplyPreset {
        preset: Preset,
        reply: Reply<Vec<String>>,
    },
    Configure {
        auto_connect: bool,
        poll: Duration,
    },
}

#[derive(Clone)]
pub struct Worker {
    tx: mpsc::Sender<Command>,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl Worker {
    /// Start the camera thread. `publish` is called with each new snapshot.
    pub fn start(
        auto_connect: bool,
        poll: Duration,
        publish: impl Fn(&Snapshot) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let mut state = State {
            camera: None,
            demo: false,
            auto_connect,
            poll,
            paused: false,
            last_attempt: None,
            error: None,
            snapshot: snapshot.clone(),
            publish: Box::new(publish),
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

    /// Queue a command and wait for its answer.
    pub async fn call<T>(&self, make: impl FnOnce(Reply<T>) -> Command) -> Result<T, String> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(make(tx))
            .map_err(|_| "The camera thread has stopped.".to_string())?;
        rx.await
            .map_err(|_| "The camera thread has stopped.".to_string())?
    }
}

struct State {
    camera: Option<SonyCamera>,
    demo: bool,
    auto_connect: bool,
    poll: Duration,
    /// The user disconnected on purpose: do not reconnect behind their back.
    paused: bool,
    last_attempt: Option<Instant>,
    error: Option<String>,
    snapshot: Arc<Mutex<Snapshot>>,
    publish: Box<dyn Fn(&Snapshot) + Send>,
}

const RETRY_EVERY: Duration = Duration::from_secs(2);
const NOT_CONNECTED: &str = "No camera is connected.";

/// Buttons the window may offer, when the camera has them.
const BUTTONS: &[u16] = &[
    code::SHUTTER_HALF,
    code::SHUTTER_FULL,
    code::MOVIE_BUTTON,
    code::AEL_BUTTON,
    code::AWBL_BUTTON,
    code::AF_MF_HOLD,
    code::FOCUS_NEAR_FAR,
];

impl State {
    fn run(&mut self, rx: mpsc::Receiver<Command>) {
        self.publish();
        loop {
            let wait = if self.camera.is_some() {
                self.poll
            } else {
                Duration::from_millis(500)
            };
            match rx.recv_timeout(wait) {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => self.idle(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn idle(&mut self) {
        if self.camera.is_some() {
            let _ = self.with_camera(|c| c.refresh().map(|_| ()));
        } else if self.auto_connect
            && !self.paused
            && self.last_attempt.is_none_or(|t| t.elapsed() >= RETRY_EVERY)
        {
            let _ = self.connect(None);
        }
    }

    fn connect(&mut self, id: Option<String>) -> Result<(), String> {
        self.camera = None;
        self.last_attempt = Some(Instant::now());
        let demo = id.as_deref() == Some(DEMO_ID);
        let opened = match &id {
            Some(id) => alphacontrol_core::open(id),
            None => alphacontrol_core::open_first(),
        };
        let result = match opened {
            Ok(camera) => {
                log::info!("connected to {} ({})", camera.info().model, camera.link());
                self.camera = Some(camera);
                self.demo = demo;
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
        if let Err(e) = &result {
            if e.is_disconnect() {
                log::warn!("lost the camera: {e}");
                self.camera = None;
                self.error = Some(e.to_string());
                // Give the camera a moment before trying again.
                self.last_attempt = Some(Instant::now());
            }
        }
        self.publish();
        result.map_err(|e| e.to_string())
    }

    fn text_of(camera: &SonyCamera, code: u16) -> String {
        camera
            .prop(code)
            .map(|p| describe(p, camera.protocol()).text)
            .unwrap_or_default()
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Connect(id, reply) => {
                self.paused = false;
                let _ = reply.send(self.connect(id));
            }
            Command::Disconnect(reply) => {
                self.camera = None;
                self.paused = true;
                self.error = None;
                self.publish();
                let _ = reply.send(Ok(()));
            }
            Command::Set { code, value, reply } => {
                let _ = reply.send(self.with_camera(|c| {
                    let outcome = c.set(code, value)?;
                    Ok(SetResult {
                        reached: outcome.reached,
                        text: Self::text_of(c, code),
                    })
                }));
            }
            Command::Nudge {
                code,
                notches,
                reply,
            } => {
                let _ = reply.send(self.with_camera(|c| {
                    let outcome = c.nudge(code, notches)?;
                    Ok(SetResult {
                        reached: outcome.reached,
                        text: Self::text_of(c, code),
                    })
                }));
            }
            Command::Button { key, down, reply } => {
                let _ = reply.send(self.with_camera(|c| {
                    let meta = props::lookup_key(&key)
                        .filter(|m| m.group == Group::Control && BUTTONS.contains(&m.code))
                        .ok_or_else(|| Error::Unsupported(format!("\"{key}\" is not a button")))?;
                    if down {
                        c.press(meta.code)?;
                    } else {
                        c.release(meta.code)?;
                    }
                    c.refresh().map(|_| ())
                }));
            }
            Command::ToggleMovie(reply) => {
                let _ = reply.send(self.with_camera(|c| c.toggle_movie()));
            }
            Command::Capture { dir, reply } => {
                let _ = reply.send(self.with_camera(|c| {
                    let saved = c.capture_still(&dir)?;
                    c.refresh()?;
                    Ok(saved.iter().map(|p| p.display().to_string()).collect())
                }));
            }
            Command::FocusNudge { amount, reply } => {
                let _ = reply.send(self.with_camera(|c| c.focus_nudge(amount)));
            }
            Command::CapturePreset { name, reply } => {
                let _ = reply.send(self.with_camera(|c| {
                    c.refresh()?;
                    Ok(capture_preset(c, name))
                }));
            }
            Command::ApplyPreset { preset, reply } => {
                let _ = reply.send(self.with_camera(|c| apply_preset(c, &preset)));
            }
            Command::Configure { auto_connect, poll } => {
                self.auto_connect = auto_connect;
                self.poll = poll;
            }
        }
    }

    fn publish(&mut self) {
        let next = match &self.camera {
            Some(camera) => Snapshot {
                status: Status::Connected,
                demo: self.demo,
                model: camera.info().model.clone(),
                link: camera.link(),
                properties: camera
                    .props()
                    .iter()
                    .map(|p| describe(p, camera.protocol()))
                    .filter(|v| v.group != Group::Control)
                    .collect(),
                controls: BUTTONS
                    .iter()
                    .filter(|&&c| camera.has_control(c))
                    .filter_map(|&c| props::lookup(c))
                    .map(|m| m.key.to_string())
                    .collect(),
                error: None,
            },
            None => Snapshot {
                error: self.error.clone(),
                ..Snapshot::default()
            },
        };
        let mut current = self.snapshot.lock().unwrap();
        if *current != next {
            *current = next;
            (self.publish)(&current);
        }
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
                State::text_of(camera, meta.code),
                wanted.label
            )),
            Err(e) if e.is_disconnect() => return Err(e),
            Err(e) => notes.push(format!("{}: {e}", meta.name)),
        }
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alphacontrol_core::sony::Timing;

    fn demo_camera() -> SonyCamera {
        let mut camera = alphacontrol_core::open(DEMO_ID).unwrap();
        camera.timing = Timing::instant();
        camera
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

        // Change everything, then bring the preset back.
        let mut camera = demo_camera();
        assert_eq!(
            apply_preset(&mut camera, &preset).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(State::text_of(&camera, code::ISO), "800");
        assert_eq!(State::text_of(&camera, code::SHUTTER_SPEED), "1/100");
        assert_eq!(
            State::text_of(&camera, code::WHITE_BALANCE),
            "Colour temperature"
        );
        assert_eq!(State::text_of(&camera, code::COLOR_TEMP), "4300 K");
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
        assert_eq!(State::text_of(&camera, code::ISO), "400");
    }

    #[tokio::test]
    async fn the_worker_serves_the_demo_camera() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let worker = Worker::start(false, Duration::from_millis(50), move |s| {
            sink.lock().unwrap().push(s.status)
        });
        assert_eq!(worker.snapshot().status, Status::Disconnected);
        assert!(worker
            .call(Command::ToggleMovie)
            .await
            .unwrap_err()
            .contains("No camera"));

        worker
            .call(|reply| Command::Connect(Some(DEMO_ID.into()), reply))
            .await
            .unwrap();
        let snapshot = worker.snapshot();
        assert_eq!(snapshot.status, Status::Connected);
        assert!(snapshot.demo);
        assert_eq!(snapshot.model, "ILCE-6100");
        assert!(snapshot.controls.contains(&"moviebutton".to_string()));
        assert!(snapshot
            .properties
            .iter()
            .all(|p| p.group != Group::Control));

        let result = worker
            .call(|reply| Command::Set {
                code: code::DRO,
                value: 0x13,
                reply,
            })
            .await
            .unwrap();
        assert!(result.reached);
        assert_eq!(result.text, "DRO Lv3");

        assert!(worker
            .call(|reply| Command::Button {
                key: "keyup".into(),
                down: true,
                reply
            })
            .await
            .is_err());

        worker.call(Command::Disconnect).await.unwrap();
        assert_eq!(worker.snapshot().status, Status::Disconnected);
        // Every change was published, ending with the disconnect.
        let seen = seen.lock().unwrap();
        assert!(seen.contains(&Status::Connected));
        assert_eq!(seen.last(), Some(&Status::Disconnected));
    }
}
