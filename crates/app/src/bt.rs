//! The Bluetooth thread: the extended link.
//!
//! It runs beside the USB thread and never blocks it. USB stays the primary
//! link; this one adds what the camera's USB remote mode lacks (zoom on the
//! a6100, the C1 and AF-ON buttons) and works with no cable at all.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alphacontrol_core::ble::{self, Advert, Button, Found, Jog, Remote, SimLink, Status};

use crate::worker::Note;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum BtState {
    /// Bluetooth is switched off in AlphaControl.
    #[default]
    Off,
    /// Switched on, but no camera has been paired yet.
    NoCamera,
    Connecting,
    Ready,
    /// Not connected, and why. The thread keeps retrying.
    Waiting(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BtSnapshot {
    pub state: BtState,
    pub name: String,
    pub status: Status,
    pub scanning: bool,
    /// Cameras the last scan saw.
    pub found: Vec<Found>,
    /// The last scan finished without finding anything.
    pub scan_empty: bool,
}

impl BtSnapshot {
    pub fn ready(&self) -> bool {
        self.state == BtState::Ready
    }
}

pub enum BtCommand {
    Configure {
        enabled: bool,
        address: Option<u64>,
    },
    Scan,
    /// Pair with (if needed) and connect to this camera.
    Pair(u64),
    Forget(u64),
    Click(Button),
    Button(Button, bool),
    Shoot,
    /// Start or keep moving. Repeat while held; movement stops by itself
    /// when the repeats stop coming.
    Jog(Jog, f32),
    Stop(Jog),
}

pub struct BtWorker {
    tx: mpsc::Sender<BtCommand>,
    snapshot: Arc<Mutex<BtSnapshot>>,
}

impl BtWorker {
    pub fn start(
        enabled: bool,
        address: Option<u64>,
        demo: bool,
        notes: mpsc::Sender<Note>,
        changed: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(BtSnapshot::default()));
        let mut state = State {
            enabled,
            address,
            demo,
            remote: None,
            last_attempt: None,
            last_alive_check: Instant::now(),
            held: None,
            view: BtSnapshot::default(),
            snapshot: snapshot.clone(),
            notes,
            changed: Box::new(changed),
        };
        std::thread::Builder::new()
            .name("bluetooth".into())
            .spawn(move || state.run(rx))
            .expect("the Bluetooth thread starts");
        Self { tx, snapshot }
    }

    pub fn snapshot(&self) -> BtSnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn send(&self, command: BtCommand) {
        let _ = self.tx.send(command);
    }
}

struct State {
    enabled: bool,
    address: Option<u64>,
    demo: bool,
    remote: Option<Remote>,
    last_attempt: Option<Instant>,
    last_alive_check: Instant,
    /// What is moving, and when it stops unless renewed.
    held: Option<(Jog, Instant)>,
    view: BtSnapshot,
    snapshot: Arc<Mutex<BtSnapshot>>,
    notes: mpsc::Sender<Note>,
    changed: Box<dyn Fn() + Send>,
}

const RETRY_EVERY: Duration = Duration::from_secs(10);
const JOG_HOLD: Duration = Duration::from_millis(700);
const NOT_READY: &str = "The camera is not connected over Bluetooth.";

impl State {
    fn run(&mut self, rx: mpsc::Receiver<BtCommand>) {
        self.publish();
        loop {
            let wait = match (&self.held, &self.remote) {
                (Some((_, until)), _) => until.saturating_duration_since(Instant::now()),
                (None, Some(_)) => Duration::from_millis(200),
                (None, None) => Duration::from_secs(1),
            };
            match rx.recv_timeout(wait) {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.housekeeping();
        }
    }

    fn housekeeping(&mut self) {
        if let Some((jog, until)) = self.held {
            if Instant::now() >= until {
                self.held = None;
                if let Some(remote) = self.remote.as_mut() {
                    let _ = remote.stop(jog);
                }
            }
        }
        if let Some(remote) = self.remote.as_mut() {
            self.view.status = remote.status();
            if self.last_alive_check.elapsed() >= Duration::from_secs(2) {
                self.last_alive_check = Instant::now();
                if !remote.is_alive() {
                    self.drop_link("The camera went out of reach.");
                }
            }
        } else if self.enabled
            && self.address.is_some()
            && self.last_attempt.is_none_or(|t| t.elapsed() >= RETRY_EVERY)
        {
            let _ = self.connect();
        }
        self.publish();
    }

    fn drop_link(&mut self, why: &str) {
        self.remote = None;
        self.held = None;
        self.view.status = Status::default();
        self.view.state = BtState::Waiting(why.into());
        self.last_attempt = Some(Instant::now());
    }

    fn connect(&mut self) -> Result<(), String> {
        let Some(address) = self.address else {
            self.view.state = BtState::NoCamera;
            return Err("No camera has been paired yet.".into());
        };
        self.remote = None;
        self.view.state = BtState::Connecting;
        self.publish();
        self.last_attempt = Some(Instant::now());
        let opened = if self.demo {
            Ok(Remote::new(Box::new(SimLink::new())))
        } else {
            ble::connect(address)
        };
        match opened {
            Ok(mut remote) => {
                self.view.name = remote.name();
                self.view.status = remote.status();
                self.view.state = BtState::Ready;
                self.remote = Some(remote);
                self.last_alive_check = Instant::now();
                self.publish();
                Ok(())
            }
            Err(e) => {
                self.view.state = BtState::Waiting(e.to_string());
                self.publish();
                Err(e.to_string())
            }
        }
    }

    fn note(&self, note: Note) {
        let _ = self.notes.send(note);
        (self.changed)();
    }

    fn with_remote(&mut self, action: impl FnOnce(&mut Remote) -> alphacontrol_core::Result<()>) {
        let result = match self.remote.as_mut() {
            Some(remote) => action(remote),
            None => {
                self.note(Note::Error(NOT_READY.into()));
                return;
            }
        };
        if let Err(e) = result {
            if e.is_disconnect() {
                self.drop_link(&e.to_string());
            }
            self.note(Note::Error(e.to_string()));
        }
    }

    fn handle(&mut self, command: BtCommand) {
        match command {
            BtCommand::Configure { enabled, address } => {
                let changed = enabled != self.enabled || address != self.address;
                self.enabled = enabled;
                self.address = address;
                if changed {
                    self.remote = None;
                    self.held = None;
                    self.last_attempt = None;
                    self.view.status = Status::default();
                    self.view.state = match (enabled, address) {
                        (false, _) => BtState::Off,
                        (true, None) => BtState::NoCamera,
                        (true, Some(_)) => BtState::Connecting,
                    };
                }
            }
            BtCommand::Scan => {
                self.view.scanning = true;
                self.view.scan_empty = false;
                self.view.found.clear();
                self.publish();
                let result = if self.demo {
                    std::thread::sleep(Duration::from_millis(400));
                    Ok(vec![Found {
                        address: 0x0000_1234_5678_9ABC,
                        name: "ILCE-6100".into(),
                        advert: Advert {
                            model_code: "E1".into(),
                            pairing_open: true,
                            remote_enabled: true,
                        },
                    }])
                } else {
                    ble::scan(6)
                };
                self.view.scanning = false;
                match result {
                    Ok(found) => {
                        self.view.scan_empty = found.is_empty();
                        self.view.found = found;
                    }
                    Err(e) => self.note(Note::Error(e.to_string())),
                }
            }
            BtCommand::Pair(address) => {
                self.enabled = true;
                self.address = Some(address);
                match self.connect() {
                    Ok(()) => self.note(Note::BluetoothPaired {
                        address,
                        name: self.view.name.clone(),
                    }),
                    Err(message) => self.note(Note::Error(message)),
                }
            }
            BtCommand::Forget(address) => {
                self.remote = None;
                self.held = None;
                self.address = None;
                self.view.state = if self.enabled {
                    BtState::NoCamera
                } else {
                    BtState::Off
                };
                self.view.name.clear();
                if !self.demo {
                    if let Err(e) = ble::forget(address) {
                        self.note(Note::Error(e.to_string()));
                    }
                }
            }
            BtCommand::Click(button) => self.with_remote(|r| r.click(button)),
            BtCommand::Button(button, down) => self.with_remote(|r| r.button(button, down)),
            BtCommand::Shoot => self.with_remote(|r| r.shoot()),
            BtCommand::Jog(jog, speed) => {
                let already = self.held.is_some_and(|(held, _)| held == jog);
                if !already {
                    if let Some((other, _)) = self.held.take() {
                        self.with_remote(|r| r.stop(other));
                    }
                    self.with_remote(|r| r.start(jog, speed));
                }
                if self.remote.is_some() {
                    self.held = Some((jog, Instant::now() + JOG_HOLD));
                }
            }
            BtCommand::Stop(jog) => {
                if self.held.is_some_and(|(held, _)| held == jog) {
                    self.held = None;
                    self.with_remote(|r| r.stop(jog));
                }
            }
        }
    }

    fn publish(&mut self) {
        if !self.enabled {
            self.view.state = BtState::Off;
        } else if self.address.is_none() {
            self.view.state = BtState::NoCamera;
        }
        let mut current = self.snapshot.lock().unwrap();
        if *current != self.view {
            *current = self.view.clone();
            drop(current);
            (self.changed)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(worker: &BtWorker, done: impl Fn(&BtSnapshot) -> bool) -> BtSnapshot {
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
    fn bluetooth_stays_off_until_asked_for() {
        let (notes, _rx) = mpsc::channel();
        let worker = BtWorker::start(false, None, true, notes, || {});
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(worker.snapshot().state, BtState::Off);
        worker.send(BtCommand::Configure {
            enabled: true,
            address: None,
        });
        wait_for(&worker, |s| s.state == BtState::NoCamera);
    }

    #[test]
    fn scan_pair_and_record_on_the_simulated_camera() {
        let (notes, rx) = mpsc::channel();
        let worker = BtWorker::start(true, None, true, notes, || {});
        worker.send(BtCommand::Scan);
        let found = wait_for(&worker, |s| !s.found.is_empty()).found;
        worker.send(BtCommand::Pair(found[0].address));
        wait_for(&worker, BtSnapshot::ready);
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            Note::BluetoothPaired { .. }
        ));

        worker.send(BtCommand::Click(Button::Record));
        wait_for(&worker, |s| s.status.recording == Some(true));
    }

    #[test]
    fn commands_without_a_connection_say_so() {
        let (notes, rx) = mpsc::channel();
        let worker = BtWorker::start(true, None, true, notes, || {});
        worker.send(BtCommand::Jog(Jog::ZoomTele, 0.5));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            Note::Error(NOT_READY.into())
        );
    }
}
