//! Sony's Bluetooth remote-commander protocol: what the RMT-P1BT remote
//! speaks.
//!
//! This is the *extended* link. USB stays the primary one, because it is
//! faster, reports every setting and does not drop out. Bluetooth adds the
//! few things the USB remote mode of older bodies lacks, most of all zoom,
//! and works with no cable at all.
//!
//! The protocol is tiny: button and jog frames written to one GATT
//! characteristic, three status flags notified on another. It is not
//! published by Sony; the byte values come from the community's work
//! (Greg Leeds, coral/freemote, Staacks/alpharemote, gethypoxic.com).

use std::sync::{Arc, Mutex};

use crate::{Error, Result};

#[cfg(windows)]
mod winrt;

/// Remote-commander GATT service.
pub const SERVICE_UUID: u128 = 0x8000ff00_ff00_ffff_ffff_ffffffffffff;
/// Commands are written here.
pub const COMMAND_UUID: u128 = 0x0000ff01_0000_1000_8000_00805f9b34fb;
/// Status flags are notified here.
pub const STATUS_UUID: u128 = 0x0000ff02_0000_1000_8000_00805f9b34fb;
/// Sony's Bluetooth company id, at the start of a camera's advertisement.
pub const SONY_COMPANY_ID: u16 = 0x012D;
/// GATT application error a camera answers with when it will not take
/// remote commands: remote control is off in its menu, or this computer was
/// paired as a phone instead of as a remote.
pub const ERROR_REMOTE_REFUSED: u8 = 0x90;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    ShutterHalf,
    ShutterFull,
    Record,
    AfOn,
    /// The camera's C1 custom button: whatever is assigned to it in the menu.
    C1,
}

impl Button {
    fn base(self) -> u8 {
        match self {
            Button::ShutterHalf => 0x06,
            Button::ShutterFull => 0x08,
            Button::Record => 0x0E,
            Button::AfOn => 0x14,
            Button::C1 => 0x20,
        }
    }
}

/// Things that move for as long as they are held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Jog {
    ZoomTele,
    ZoomWide,
    FocusNear,
    FocusFar,
}

impl Jog {
    fn base(self) -> u8 {
        match self {
            Jog::ZoomTele => 0x44,
            Jog::ZoomWide => 0x46,
            Jog::FocusNear => 0x6A,
            Jog::FocusFar => 0x6C,
        }
    }

    /// Slowest and fastest speed byte the camera accepts.
    fn speed_range(self) -> (u8, u8) {
        match self {
            Jog::ZoomTele | Jog::ZoomWide => (0x10, 0x7F),
            Jog::FocusNear | Jog::FocusFar => (0x00, 0x7F),
        }
    }

    pub fn is_zoom(self) -> bool {
        matches!(self, Jog::ZoomTele | Jog::ZoomWide)
    }
}

pub fn button_frame(button: Button, down: bool) -> [u8; 2] {
    [0x01, button.base() | down as u8]
}

/// `speed` runs from 0.0 (slowest) to 1.0 (fastest); None releases.
pub fn jog_frame(jog: Jog, speed: Option<f32>) -> [u8; 3] {
    match speed {
        Some(speed) => {
            let (min, max) = jog.speed_range();
            let step = min as f32 + speed.clamp(0.0, 1.0) * (max - min) as f32;
            [0x02, jog.base() | 1, step.round() as u8]
        }
        None => [0x02, jog.base(), 0x00],
    }
}

/// What the camera tells a remote: three flags and nothing else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub focus_acquired: Option<bool>,
    pub shutter_active: Option<bool>,
    pub recording: Option<bool>,
}

impl Status {
    /// Fold one notification into the flags. Unknown ones are ignored.
    pub fn apply(&mut self, notification: &[u8]) {
        let [_, field, value, ..] = notification else {
            return;
        };
        let on = Some(value & 0x20 != 0);
        match field {
            0x3F => self.focus_acquired = on,
            0xA0 => self.shutter_active = on,
            0xD5 => self.recording = on,
            _ => {}
        }
    }
}

/// A camera seen advertising over Bluetooth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advert {
    /// Two-letter model family, e.g. "E1" for E-mount bodies.
    pub model_code: String,
    /// The camera is on its pairing screen.
    pub pairing_open: bool,
    /// "Bluetooth Rmt Ctrl" is on.
    pub remote_enabled: bool,
}

/// Read the payload of Sony's manufacturer data (the bytes after the
/// company id). None when it is not a camera.
pub fn parse_advert(data: &[u8]) -> Option<Advert> {
    // 03 00 = camera, then protocol version, a spare byte, the model code,
    // then <tag> <value> 00 triplets.
    let [0x03, 0x00, _version, _, m0, m1, tags @ ..] = data else {
        return None;
    };
    let mut advert = Advert {
        model_code: String::from_utf8_lossy(&[*m0, *m1]).into_owned(),
        pairing_open: false,
        remote_enabled: false,
    };
    for tag in tags.chunks(3) {
        if let [0x22, flags, ..] = tag {
            advert.pairing_open = flags & 0x40 != 0;
            advert.remote_enabled = flags & 0x02 != 0;
        }
    }
    Some(advert)
}

/// A camera found by [`scan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Bluetooth address; pass it to [`connect`].
    pub address: u64,
    pub name: String,
    pub advert: Advert,
}

pub fn format_address(address: u64) -> String {
    let b = address.to_be_bytes();
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        b[2], b[3], b[4], b[5], b[6], b[7]
    )
}

/// The wire under a [`Remote`]: a real GATT connection or the simulator.
pub trait Link: Send {
    fn write(&mut self, frame: &[u8]) -> Result<()>;
    /// Notifications received since the last call.
    fn drain(&mut self) -> Vec<Vec<u8>>;
    fn is_alive(&self) -> bool;
    fn name(&self) -> String;
}

/// A connected camera, seen as its Bluetooth remote sees it.
pub struct Remote {
    link: Box<dyn Link>,
    status: Status,
    held: Vec<Jog>,
}

impl Remote {
    pub fn new(link: Box<dyn Link>) -> Self {
        Self {
            link,
            status: Status::default(),
            held: Vec::new(),
        }
    }

    pub fn name(&self) -> String {
        self.link.name()
    }

    pub fn is_alive(&self) -> bool {
        self.link.is_alive()
    }

    /// Take in whatever the camera has notified and return the flags.
    pub fn status(&mut self) -> Status {
        for notification in self.link.drain() {
            self.status.apply(&notification);
        }
        self.status
    }

    fn send(&mut self, frame: &[u8]) -> Result<()> {
        log::debug!("bluetooth write {frame:02X?}");
        self.link.write(frame)
    }

    pub fn button(&mut self, button: Button, down: bool) -> Result<()> {
        self.send(&button_frame(button, down))
    }

    /// Press and release.
    pub fn click(&mut self, button: Button) -> Result<()> {
        self.button(button, true)?;
        std::thread::sleep(std::time::Duration::from_millis(80));
        self.button(button, false)
    }

    /// Take a picture. The half-press has to wrap the full press, or the
    /// camera is left thinking the shutter button is still down.
    pub fn shoot(&mut self) -> Result<()> {
        self.button(Button::ShutterHalf, true)?;
        self.button(Button::ShutterFull, true)?;
        std::thread::sleep(std::time::Duration::from_millis(120));
        self.button(Button::ShutterFull, false)?;
        self.button(Button::ShutterHalf, false)
    }

    /// Start moving; keeps going until [`Remote::stop`].
    pub fn start(&mut self, jog: Jog, speed: f32) -> Result<()> {
        self.send(&jog_frame(jog, Some(speed)))?;
        if !self.held.contains(&jog) {
            self.held.push(jog);
        }
        Ok(())
    }

    pub fn stop(&mut self, jog: Jog) -> Result<()> {
        self.held.retain(|j| *j != jog);
        self.send(&jog_frame(jog, None))
    }

    /// Release everything that is held. Call before letting go of the
    /// connection so the lens does not keep running.
    pub fn stop_all(&mut self) {
        for jog in std::mem::take(&mut self.held) {
            let _ = self.link.write(&jog_frame(jog, None));
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop_all();
    }
}

/// Whether this build can use Bluetooth at all.
pub const SUPPORTED: bool = cfg!(windows);

/// Look for Sony cameras advertising nearby for about `seconds`.
pub fn scan(seconds: u32) -> Result<Vec<Found>> {
    #[cfg(windows)]
    {
        winrt::scan(seconds)
    }
    #[cfg(not(windows))]
    {
        let _ = seconds;
        Err(unsupported())
    }
}

/// Connect to a camera as its Bluetooth remote, pairing first if Windows
/// does not know the camera yet (the camera must then be on its pairing
/// screen).
pub fn connect(address: u64) -> Result<Remote> {
    #[cfg(windows)]
    {
        winrt::connect(address).map(|link| Remote::new(Box::new(link)))
    }
    #[cfg(not(windows))]
    {
        let _ = address;
        Err(unsupported())
    }
}

/// Make Windows forget the pairing, so the camera can be paired afresh.
pub fn forget(address: u64) -> Result<()> {
    #[cfg(windows)]
    {
        winrt::forget(address)
    }
    #[cfg(not(windows))]
    {
        let _ = address;
        Err(unsupported())
    }
}

#[cfg(not(windows))]
fn unsupported() -> Error {
    Error::Unsupported("Bluetooth is available on Windows only.".into())
}

/// The message for a camera that refuses remote commands.
pub(crate) fn refused() -> Error {
    Error::Unsupported(
        "The camera refused the command. Set MENU \u{203a} Network \u{203a} Bluetooth Rmt Ctrl \
         to On. If it is already on, remove the pairing and pair again from the camera's \
         Pairing screen."
            .into(),
    )
}

/// Stand-in for a camera on the other end of the Bluetooth link, for the
/// demo mode and for tests.
#[derive(Clone, Default)]
pub struct SimLink(Arc<Mutex<SimState>>);

#[derive(Default)]
struct SimState {
    frames: Vec<Vec<u8>>,
    pending: Vec<Vec<u8>>,
    recording: bool,
    refuse: bool,
}

impl SimLink {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every frame written so far.
    pub fn frames(&self) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().frames.clone()
    }

    /// Behave like a camera with "Bluetooth Rmt Ctrl" switched off.
    pub fn refuse_commands(&self, refuse: bool) {
        self.0.lock().unwrap().refuse = refuse;
    }
}

impl Link for SimLink {
    fn write(&mut self, frame: &[u8]) -> Result<()> {
        let mut s = self.0.lock().unwrap();
        if s.refuse {
            return Err(refused());
        }
        s.frames.push(frame.to_vec());
        match frame {
            [0x01, 0x0F] => {
                s.recording = !s.recording;
                let flag = if s.recording { 0x20 } else { 0x00 };
                s.pending.push(vec![0x02, 0xD5, flag]);
            }
            [0x01, 0x07] | [0x01, 0x15] => s.pending.push(vec![0x02, 0x3F, 0x20]),
            [0x01, 0x06] | [0x01, 0x14] => s.pending.push(vec![0x02, 0x3F, 0x00]),
            [0x01, 0x09] => {
                s.pending.push(vec![0x02, 0xA0, 0x20]);
                s.pending.push(vec![0x02, 0xA0, 0x00]);
            }
            _ => {}
        }
        Ok(())
    }

    fn drain(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.0.lock().unwrap().pending)
    }

    fn is_alive(&self) -> bool {
        true
    }

    fn name(&self) -> String {
        "ILCE-6100 (simulated)".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_two_bytes_with_the_low_bit_for_down() {
        assert_eq!(button_frame(Button::ShutterHalf, true), [0x01, 0x07]);
        assert_eq!(button_frame(Button::ShutterHalf, false), [0x01, 0x06]);
        assert_eq!(button_frame(Button::ShutterFull, true), [0x01, 0x09]);
        assert_eq!(button_frame(Button::Record, true), [0x01, 0x0F]);
        assert_eq!(button_frame(Button::Record, false), [0x01, 0x0E]);
        assert_eq!(button_frame(Button::AfOn, true), [0x01, 0x15]);
        assert_eq!(button_frame(Button::C1, true), [0x01, 0x21]);
    }

    #[test]
    fn jogs_carry_a_speed_and_release_with_zero() {
        assert_eq!(jog_frame(Jog::ZoomTele, Some(0.0)), [0x02, 0x45, 0x10]);
        assert_eq!(jog_frame(Jog::ZoomTele, Some(1.0)), [0x02, 0x45, 0x7F]);
        assert_eq!(jog_frame(Jog::ZoomTele, None), [0x02, 0x44, 0x00]);
        assert_eq!(jog_frame(Jog::ZoomWide, Some(9.0)), [0x02, 0x47, 0x7F]);
        assert_eq!(jog_frame(Jog::ZoomWide, None), [0x02, 0x46, 0x00]);
        assert_eq!(jog_frame(Jog::FocusNear, Some(0.0)), [0x02, 0x6B, 0x00]);
        assert_eq!(jog_frame(Jog::FocusFar, Some(1.0)), [0x02, 0x6D, 0x7F]);
        assert_eq!(jog_frame(Jog::FocusFar, None), [0x02, 0x6C, 0x00]);
    }

    #[test]
    fn status_notifications_set_three_flags() {
        let mut status = Status::default();
        status.apply(&[0x02, 0x3F, 0x20]);
        status.apply(&[0x02, 0xD5, 0x20]);
        status.apply(&[0x02, 0xA0, 0x00]);
        status.apply(&[0x02, 0x99, 0x20]);
        status.apply(&[0x02]);
        assert_eq!(
            status,
            Status {
                focus_acquired: Some(true),
                shutter_active: Some(false),
                recording: Some(true),
            }
        );
    }

    #[test]
    fn advertisements_say_whether_the_camera_is_ready_to_pair() {
        let open = parse_advert(&[0x03, 0x00, 0x64, 0x00, 0x45, 0x31, 0x22, 0xEF, 0x00]).unwrap();
        assert_eq!(open.model_code, "E1");
        assert!(open.pairing_open && open.remote_enabled);
        let closed = parse_advert(&[
            0x03, 0x00, 0x64, 0x00, 0x45, 0x31, 0x21, 0x40, 0x00, 0x22, 0xAD, 0x00,
        ])
        .unwrap();
        assert!(!closed.pairing_open && !closed.remote_enabled);
        // Not a camera.
        assert_eq!(parse_advert(&[0x01, 0x00, 0x64, 0x00, 0x45, 0x31]), None);
    }

    #[test]
    fn a_shot_wraps_the_full_press_in_the_half_press() {
        let link = SimLink::new();
        let mut remote = Remote::new(Box::new(link.clone()));
        remote.shoot().unwrap();
        assert_eq!(
            link.frames(),
            [[0x01, 0x07], [0x01, 0x09], [0x01, 0x08], [0x01, 0x06]]
        );
    }

    #[test]
    fn dropping_the_remote_releases_a_held_zoom() {
        let link = SimLink::new();
        let mut remote = Remote::new(Box::new(link.clone()));
        remote.start(Jog::ZoomTele, 0.5).unwrap();
        drop(remote);
        assert_eq!(link.frames().last().unwrap(), &[0x02, 0x44, 0x00]);
    }

    #[test]
    fn recording_is_reported_back() {
        let link = SimLink::new();
        let mut remote = Remote::new(Box::new(link));
        remote.click(Button::Record).unwrap();
        assert_eq!(remote.status().recording, Some(true));
        remote.click(Button::Record).unwrap();
        assert_eq!(remote.status().recording, Some(false));
    }

    #[test]
    fn a_camera_with_remote_control_off_explains_itself() {
        let link = SimLink::new();
        link.refuse_commands(true);
        let mut remote = Remote::new(Box::new(link));
        let error = remote.click(Button::Record).unwrap_err().to_string();
        assert!(error.contains("Bluetooth Rmt Ctrl"), "{error}");
    }

    #[test]
    fn addresses_print_the_usual_way() {
        assert_eq!(format_address(0x0000_A1B2_C3D4_E5F6), "A1:B2:C3:D4:E5:F6");
    }
}
