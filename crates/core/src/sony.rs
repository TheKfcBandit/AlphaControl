//! Sony's "PC Remote" PTP extension.
//!
//! The camera is driven entirely through property reads, property writes and
//! button presses. Live view is a separate object (handle 0xFFFFC002) that a
//! host has to fetch frame by frame; AlphaControl never asks for it, so the
//! camera never has to encode it.

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use log::{debug, warn};

use crate::codec::{dt, encode_int, Reader, Value};
use crate::error::{Error, Result};
use crate::props::{self, code, SetMethod, StepOrder};
use crate::ptp::{self, expect_ok, DataPhase, DeviceInfo, ObjectInfo, Transport};

pub mod op {
    pub const SDIO_CONNECT: u16 = 0x9201;
    pub const SDIO_GET_EXT_DEVICE_INFO: u16 = 0x9202;
    pub const SET_VALUE: u16 = 0x9205;
    pub const CONTROL: u16 = 0x9207;
    pub const GET_ALL_PROPS: u16 = 0x9209;
}

pub const VENDOR_SONY: u32 = 0x0000_0011;
/// "For models earlier than 2020": exposure values are notched up and down.
pub const PROTOCOL_V2: u16 = 200;
/// "For 2020 models or later": every value can be written directly.
pub const PROTOCOL_V3: u16 = 300;

/// Handle of the still image waiting in the camera's buffer.
const HANDLE_CAPTURED_IMAGE: u32 = 0xFFFF_C001;

const BUTTON_UP: i64 = 1;
const BUTTON_DOWN: i64 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Form {
    None,
    Range { min: i64, max: i64, step: i64 },
    Enum(Vec<i64>),
}

/// One entry of the camera's property list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropDesc {
    pub code: u16,
    pub datatype: u16,
    /// Raw GetSet byte. On v2 bodies bit 7 marks a control (button).
    pub get_set: u8,
    /// Raw IsEnabled byte: 0 greyed out, 1 enabled, 2 display only.
    pub is_enabled: u8,
    /// Our reading of the two bytes above: the camera accepts a change now.
    pub enabled: bool,
    pub default: Value,
    pub current: Value,
    pub form: Form,
}

impl PropDesc {
    pub fn int(&self) -> Option<i64> {
        self.current.as_int()
    }
}

/// Settings a v2 body marks "display only" but still lets us change.
const V2_SETTABLE_WHEN_DISPLAY_ONLY: &[u16] = &[code::FOCUS_MODE, code::METERING];
/// Settings a v2 body lets us change whatever it reports.
const V2_ALWAYS_SETTABLE: &[u16] = &[code::FLASH_MODE];

fn is_settable(code: u16, get_set: u8, is_enabled: u8, protocol: u16) -> bool {
    if protocol >= PROTOCOL_V3 {
        return is_enabled == 1 && get_set == 1;
    }
    if get_set & 0x80 != 0 || V2_ALWAYS_SETTABLE.contains(&code) {
        return true;
    }
    match is_enabled {
        1 => true,
        2 => V2_SETTABLE_WHEN_DISPLAY_ONLY.contains(&code),
        _ => false,
    }
}

fn parse_prop(r: &mut Reader<'_>, protocol: u16) -> Result<PropDesc> {
    let code = r.u16()?;
    let datatype = r.u16()?;
    let get_set = r.u8()?;
    let is_enabled = r.u8()?;
    let default = r.value(datatype)?;
    let current = r.value(datatype)?;
    let form = match r.u8()? {
        0x01 => {
            let mut next = || r.value(datatype).map(|v| v.as_int().unwrap_or(0));
            Form::Range {
                min: next()?,
                max: next()?,
                step: next()?,
            }
        }
        0x02 => {
            let read_list = |r: &mut Reader<'_>| -> Result<Vec<i64>> {
                let n = r.u16()? as usize;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(r.value(datatype)?.as_int().unwrap_or(0));
                }
                Ok(items)
            };
            let mut items = read_list(r)?;
            // 2024 bodies follow the list of all values with a second list of
            // the values available right now. A property code is always
            // 0x5xxx or 0xDxxx, so a small number here must be a count.
            if protocol >= PROTOCOL_V3 && r.peek_u16().is_some_and(|n| n < 0x200) {
                items = read_list(r)?;
            }
            Form::Enum(items)
        }
        _ => Form::None,
    };
    Ok(PropDesc {
        code,
        datatype,
        get_set,
        is_enabled,
        enabled: is_settable(code, get_set, is_enabled, protocol),
        default,
        current,
        form,
    })
}

/// Parse the answer to GetAllExtDevicePropInfo.
///
/// A property we cannot parse ends the list, because without its length we
/// cannot find the next one; everything before it is kept.
pub fn parse_all_props(data: &[u8], protocol: u16) -> Result<Vec<PropDesc>> {
    let mut r = Reader::new(data);
    let count = r.u64()? & 0xFFFF_FFFF;
    let mut props = Vec::with_capacity(count.min(512) as usize);
    while r.remaining() >= 6 {
        let at = r.position();
        match parse_prop(&mut r, protocol) {
            Ok(p) => props.push(p),
            Err(e) => {
                warn!("property list cut short at offset {at}: {e}");
                break;
            }
        }
    }
    if props.is_empty() && count > 0 {
        return Err(Error::Protocol("property list could not be read".into()));
    }
    Ok(props)
}

/// How long to wait for the camera at each stage of a change.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Pause between polls while waiting for a value to change.
    pub poll: Duration,
    /// Pause after a value changed before trusting it has stopped moving.
    pub settle: Duration,
    /// Give up waiting for a value to change after this long.
    pub change_timeout: Duration,
    /// Time a button stays down for a click.
    pub click: Duration,
    /// Longest we hold the shutter half-pressed waiting for focus.
    pub focus_timeout: Duration,
    /// Longest we wait for a captured still to become downloadable.
    pub image_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(80),
            settle: Duration::from_millis(120),
            change_timeout: Duration::from_millis(2500),
            click: Duration::from_millis(120),
            focus_timeout: Duration::from_millis(1500),
            image_timeout: Duration::from_secs(8),
        }
    }
}

impl Timing {
    /// No waiting at all, for a simulated camera that changes instantly.
    pub fn instant() -> Self {
        Self {
            poll: Duration::ZERO,
            settle: Duration::ZERO,
            change_timeout: Duration::from_millis(50),
            click: Duration::ZERO,
            focus_timeout: Duration::from_millis(50),
            image_timeout: Duration::from_millis(50),
        }
    }
}

/// Result of asking for a value: where the camera ended up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetOutcome {
    pub value: i64,
    /// False when the camera settled on something else, e.g. because the
    /// requested value is not available with the current lens or mode.
    pub reached: bool,
}

pub struct SonyCamera {
    transport: Box<dyn Transport>,
    info: DeviceInfo,
    protocol: u16,
    /// Every setting and control code the camera said it supports.
    supported: Vec<u16>,
    props: Vec<PropDesc>,
    pub timing: Timing,
}

impl SonyCamera {
    /// Run Sony's connection handshake and read the first property list.
    pub fn connect(mut transport: Box<dyn Transport>) -> Result<Self> {
        let t = transport.as_mut();
        let info = DeviceInfo::parse(
            &expect_ok(
                t,
                "GetDeviceInfo",
                ptp::op::GET_DEVICE_INFO,
                &[],
                DataPhase::In,
            )?
            .data,
        )?;
        debug!(
            "connected to {} {} (vendor extension 0x{:X})",
            info.manufacturer, info.model, info.vendor_extension_id
        );

        if !info.supports(op::SDIO_CONNECT) {
            let sony = info.vendor_extension_id == VENDOR_SONY
                || info.manufacturer.to_lowercase().contains("sony");
            return Err(Error::WrongMode(if sony {
                format!(
                    "{} is connected but not in remote mode. On the camera set MENU > Setup > USB Connection to \"PC Remote\", then reconnect the cable.",
                    info.model
                )
            } else {
                format!(
                    "{} {} is not a Sony camera in PC Remote mode.",
                    info.manufacturer, info.model
                )
            }));
        }

        // Phases 1 and 2 switch the camera to remote control; phase 3 comes
        // after we have asked what it supports.
        for phase in [1, 2] {
            expect_ok(
                t,
                "SDIO connect",
                op::SDIO_CONNECT,
                &[phase, 0, 0],
                DataPhase::In,
            )?;
        }
        let (protocol, supported) = Self::negotiate_protocol(t)?;
        expect_ok(
            t,
            "SDIO connect",
            op::SDIO_CONNECT,
            &[3, 0, 0],
            DataPhase::In,
        )?;

        let mut camera = Self {
            transport,
            info,
            protocol,
            supported,
            props: Vec::new(),
            timing: Timing::default(),
        };

        // Bodies that have a "settings priority" switch only obey the
        // computer once it is set to 1. The a6100 does not have it.
        if camera.supported.contains(&code::PRIORITY_MODE) {
            if let Err(e) = camera.set_direct(code::PRIORITY_MODE, dt::UINT8, 1) {
                if e.is_disconnect() {
                    return Err(e);
                }
                debug!("could not take settings priority: {e}");
            }
        }
        camera.refresh()?;
        Ok(camera)
    }

    /// Ask for the newest protocol; older bodies answer with the version they
    /// speak. If the camera rejects the question outright, ask for v2.
    fn negotiate_protocol(t: &mut dyn Transport) -> Result<(u16, Vec<u16>)> {
        let mut last_error = None;
        for request in [PROTOCOL_V3 as u32, PROTOCOL_V2 as u32] {
            let params: &[u32] = if request == PROTOCOL_V3 as u32 {
                &[request, 1]
            } else {
                &[request]
            };
            // The camera can answer with an empty list while it is still
            // switching modes, so ask a few times.
            for _ in 0..20 {
                match expect_ok(
                    t,
                    "GetExtDeviceInfo",
                    op::SDIO_GET_EXT_DEVICE_INFO,
                    params,
                    DataPhase::In,
                ) {
                    Ok(resp) if resp.data.len() >= 2 => {
                        let mut r = Reader::new(&resp.data);
                        let version = r.u16()?;
                        debug!("camera speaks Sony protocol {version}");
                        // Two lists follow: settings, then controls.
                        let mut supported = r.u16_array().unwrap_or_default();
                        supported.extend(r.u16_array().unwrap_or_default());
                        let protocol = if version >= PROTOCOL_V3 {
                            PROTOCOL_V3
                        } else {
                            PROTOCOL_V2
                        };
                        return Ok((protocol, supported));
                    }
                    Ok(_) => sleep(Duration::from_millis(50)),
                    Err(e) if e.is_disconnect() => return Err(e),
                    Err(e) => {
                        last_error = Some(e);
                        break;
                    }
                }
            }
        }
        Err(last_error
            .unwrap_or_else(|| Error::Protocol("camera did not report its capabilities".into())))
    }

    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    pub fn protocol(&self) -> u16 {
        self.protocol
    }

    pub fn link(&self) -> String {
        self.transport.describe()
    }

    pub fn props(&self) -> &[PropDesc] {
        &self.props
    }

    pub fn prop(&self, code: u16) -> Option<&PropDesc> {
        self.props.iter().find(|p| p.code == code)
    }

    /// The camera has this button. Newer bodies leave controls out of the
    /// property list, so the handshake's list counts too.
    pub fn has_control(&self, code: u16) -> bool {
        self.supported.contains(&code) || self.prop(code).is_some()
    }

    fn require_control(&self, code: u16) -> Result<()> {
        if self.has_control(code) {
            return Ok(());
        }
        Err(Error::Unsupported(format!(
            "this camera does not offer the {} control",
            props::lookup(code)
                .map(|m| m.name.to_lowercase())
                .unwrap_or_else(|| format!("0x{code:04X}"))
        )))
    }

    fn current(&self, code: u16) -> Option<i64> {
        self.prop(code).and_then(PropDesc::int)
    }

    /// Read every property from the camera.
    pub fn refresh(&mut self) -> Result<&[PropDesc]> {
        let resp = expect_ok(
            self.transport.as_mut(),
            "GetAllDevicePropData",
            op::GET_ALL_PROPS,
            &[],
            DataPhase::In,
        )?;
        self.props = parse_all_props(&resp.data, self.protocol)?;
        Ok(&self.props)
    }

    /// The camera's property list exactly as it came off the wire, for bug
    /// reports.
    pub fn raw_props(&mut self) -> Result<Vec<u8>> {
        Ok(expect_ok(
            self.transport.as_mut(),
            "GetAllDevicePropData",
            op::GET_ALL_PROPS,
            &[],
            DataPhase::In,
        )?
        .data)
    }

    /// Write a value in one go (SetExtDevicePropValue).
    pub fn set_direct(&mut self, code: u16, datatype: u16, value: i64) -> Result<()> {
        let data = encode_int(datatype, value)?;
        expect_ok(
            self.transport.as_mut(),
            &format!("set 0x{code:04X}"),
            op::SET_VALUE,
            &[code as u32],
            DataPhase::Out(&data),
        )?;
        Ok(())
    }

    /// Operate a control (ControlDevice): a button, a notch or a nudge.
    pub fn control(&mut self, code: u16, datatype: u16, value: i64) -> Result<()> {
        let data = encode_int(datatype, value)?;
        expect_ok(
            self.transport.as_mut(),
            &format!("control 0x{code:04X}"),
            op::CONTROL,
            &[code as u32],
            DataPhase::Out(&data),
        )?;
        Ok(())
    }

    /// Notch a stepped setting up (positive) or down (negative).
    pub fn step(&mut self, code: u16, notches: i8) -> Result<()> {
        if notches == 0 {
            return Ok(());
        }
        self.control(code, dt::UINT8, notches as u8 as i64)
    }

    pub fn press(&mut self, code: u16) -> Result<()> {
        self.control(code, dt::UINT16, BUTTON_DOWN)
    }

    pub fn release(&mut self, code: u16) -> Result<()> {
        self.control(code, dt::UINT16, BUTTON_UP)
    }

    /// Press and release a button.
    pub fn click(&mut self, code: u16) -> Result<()> {
        self.press(code)?;
        sleep(self.timing.click);
        self.release(code)
    }

    fn require(&self, code: u16) -> Result<&PropDesc> {
        self.prop(code).ok_or_else(|| {
            Error::Unsupported(format!(
                "this camera does not offer {}",
                props::lookup(code)
                    .map(|m| m.name.to_lowercase())
                    .unwrap_or_else(|| format!("property 0x{code:04X}"))
            ))
        })
    }

    /// Poll until `done` says so or the change timeout passes.
    fn wait_until(&mut self, mut done: impl FnMut(&Self) -> bool) -> Result<bool> {
        let deadline = Instant::now() + self.timing.change_timeout;
        loop {
            self.refresh()?;
            if done(self) {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            sleep(self.timing.poll);
        }
    }

    /// Change a setting to `target`, whichever way this camera needs.
    pub fn set(&mut self, code: u16, target: i64) -> Result<SetOutcome> {
        self.refresh()?;
        let desc = self.require(code)?.clone();
        let name = props::lookup(code)
            .map(|m| m.name.to_string())
            .unwrap_or_else(|| format!("Property 0x{code:04X}"));
        let Some(current) = desc.int() else {
            return Err(Error::Unsupported(format!("{name} is not a number")));
        };
        if props::values_equal(code, current, target) {
            return Ok(SetOutcome {
                value: current,
                reached: true,
            });
        }
        let method = props::set_method(code, self.protocol);
        if matches!(method, SetMethod::ReadOnly | SetMethod::Button) {
            return Err(Error::Unsupported(format!(
                "{name} cannot be set from the computer"
            )));
        }
        if !desc.enabled {
            return Err(Error::Unsupported(crate::advice::why_locked(
                code,
                crate::advice::Facts(&self.props),
            )));
        }
        match method {
            SetMethod::Step(order) => self.step_to(code, target, order),
            _ => {
                self.set_direct(code, desc.datatype, target)?;
                let reached = self.wait_until(|c| {
                    c.current(code)
                        .is_some_and(|v| props::values_equal(code, v, target))
                })?;
                Ok(SetOutcome {
                    value: self.current(code).unwrap_or(current),
                    reached,
                })
            }
        }
    }

    /// Notch a stepped setting until it reads `target`.
    ///
    /// The first move jumps the whole distance. Cameras list values they
    /// cannot actually select (ISO 50 in movie mode, apertures the lens does
    /// not have), so a jump can land short or long; after it we walk one
    /// notch at a time and stop as soon as we would turn around twice.
    fn step_to(&mut self, code: u16, target: i64, order: StepOrder) -> Result<SetOutcome> {
        const MAX_MOVES: usize = 80;
        let mut first = true;
        let mut last_direction = 0i64;
        let mut turns = 0;

        for _ in 0..MAX_MOVES {
            let desc = self.require(code)?.clone();
            let current = desc.int().unwrap_or_default();
            if props::values_equal(code, current, target) {
                return Ok(SetOutcome {
                    value: current,
                    reached: true,
                });
            }
            let Some(to) = props::step_position(order, &desc, target) else {
                return Err(Error::Unsupported(format!(
                    "the camera does not list that value for {}",
                    props::lookup(code)
                        .map(|m| m.name)
                        .unwrap_or("this setting")
                )));
            };
            let distance = match props::step_position(order, &desc, current) {
                Some(from) => to - from,
                // Current value is off our map (e.g. Bulb): head for the
                // target one notch at a time from the slow end.
                None => 1,
            };
            if distance == 0 {
                break; // as close as the camera's notches allow
            }
            let direction = distance.signum();
            if last_direction != 0 && direction != last_direction {
                turns += 1;
                if turns >= 2 {
                    break; // oscillating around a value we cannot select
                }
            }
            last_direction = direction;

            let notches = if first {
                distance.clamp(-100, 100)
            } else {
                direction
            };
            first = false;
            self.step(code, notches as i8)?;

            let moved = self.wait_until(|c| c.current(code) != Some(current))?;
            if !moved {
                break; // hit the end of what the lens or mode allows
            }
            if !self.timing.settle.is_zero() {
                sleep(self.timing.settle);
                self.refresh()?;
            }
        }

        let value = self.current(code).unwrap_or_default();
        Ok(SetOutcome {
            value,
            reached: props::values_equal(code, value, target),
        })
    }

    /// Notch a setting by `notches` and report where it landed.
    pub fn nudge(&mut self, code: u16, notches: i8) -> Result<SetOutcome> {
        self.refresh()?;
        let desc = self.require(code)?.clone();
        let before = desc.int().unwrap_or_default();
        match props::set_method(code, self.protocol) {
            SetMethod::Step(_) => {
                self.step(code, notches)?;
                self.wait_until(|c| c.current(code) != Some(before))?;
                let value = self.current(code).unwrap_or(before);
                Ok(SetOutcome {
                    value,
                    reached: value != before,
                })
            }
            // Newer bodies have no notch command: move along the list.
            SetMethod::Direct => {
                let Form::Enum(items) = &desc.form else {
                    return Err(Error::Unsupported(
                        "this setting has no list of values".into(),
                    ));
                };
                let at = items.iter().position(|&v| v == before).unwrap_or(0) as i64;
                let to = (at + notches as i64).clamp(0, items.len() as i64 - 1) as usize;
                self.set(code, items[to])
            }
            _ => Err(Error::Unsupported("this setting cannot be changed".into())),
        }
    }

    /// Start or stop movie recording. Returns true when now recording.
    pub fn toggle_movie(&mut self) -> Result<bool> {
        self.require_control(code::MOVIE_BUTTON)?;
        self.refresh()?;
        let before = self.current(code::MOVIE_STATE);
        self.click(code::MOVIE_BUTTON)?;
        self.wait_until(|c| c.current(code::MOVIE_STATE) != before)?;
        Ok(self.current(code::MOVIE_STATE) == Some(1))
    }

    /// Move focus manually. Positive is towards infinity; magnitude 1 to 7
    /// sets the size of the move.
    pub fn focus_nudge(&mut self, amount: i8) -> Result<()> {
        self.require_control(code::FOCUS_NEAR_FAR)?;
        self.control(code::FOCUS_NEAR_FAR, dt::INT16, amount.clamp(-7, 7) as i64)
    }

    /// Drive a power zoom over USB: positive towards tele, negative towards
    /// wide, zero stops. The lens keeps moving until told to stop. Only
    /// bodies that list the zoom control have this; the a6100 does not.
    pub fn zoom(&mut self, direction: i8) -> Result<()> {
        self.require_control(code::ZOOM_OPERATION)?;
        let (datatype, limit) = match self.prop(code::ZOOM_OPERATION) {
            Some(p) => (
                p.datatype,
                match p.form {
                    Form::Range { max, .. } if max >= 1 => max.min(127) as i8,
                    _ => 1,
                },
            ),
            None => (dt::INT8, 1),
        };
        self.control(
            code::ZOOM_OPERATION,
            datatype,
            direction.clamp(-limit, limit) as i64,
        )
    }

    fn still_waiting(&self) -> bool {
        // 0x8000 flags "an image is ready"; the low bits count what is queued.
        self.current(code::OBJECT_IN_MEMORY).unwrap_or(0) >= 0x8000
    }

    /// EXPERIMENT ONLY, never used by the app: fetch one live view frame and
    /// throw it away, returning its size. `alphactl experiment hdmi` uses it
    /// to find out whether the camera keeps its HDMI output alive only while
    /// a computer asks for live view.
    pub fn experimental_live_view_frame(&mut self) -> Result<usize> {
        const HANDLE_LIVE_VIEW: u32 = 0xFFFF_C002;
        let frame = expect_ok(
            self.transport.as_mut(),
            "GetObject (live view)",
            ptp::op::GET_OBJECT,
            &[HANDLE_LIVE_VIEW],
            DataPhase::In,
        )?;
        Ok(frame.data.len())
    }

    /// Download the still waiting in the camera's buffer, if there is one.
    /// It is saved into `dir`, or thrown away when `dir` is None. Returns the
    /// saved path.
    pub fn fetch_pending_still(&mut self, dir: Option<&Path>) -> Result<Option<PathBuf>> {
        if !self.still_waiting() {
            return Ok(None);
        }
        let t = self.transport.as_mut();
        let info = ObjectInfo::parse(
            &expect_ok(
                t,
                "GetObjectInfo",
                ptp::op::GET_OBJECT_INFO,
                &[HANDLE_CAPTURED_IMAGE],
                DataPhase::In,
            )?
            .data,
        )?;
        let image = expect_ok(
            t,
            "GetObject",
            ptp::op::GET_OBJECT,
            &[HANDLE_CAPTURED_IMAGE],
            DataPhase::In,
        )?
        .data;
        self.refresh()?;
        let Some(dir) = dir else {
            return Ok(None);
        };
        std::fs::create_dir_all(dir)?;
        let name = Path::new(&info.filename.replace('\\', "/"))
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "capture.jpg".into());
        let path = unused_path(dir, &name);
        std::fs::write(&path, image)?;
        Ok(Some(path))
    }

    /// Take a still. When the camera is set to hand stills to the computer
    /// they are saved into `dir` and their paths returned; otherwise the
    /// picture stays on the card and the list is empty.
    pub fn capture_still(&mut self, dir: &Path) -> Result<Vec<PathBuf>> {
        self.require_control(code::SHUTTER_FULL)?;
        self.refresh()?;
        // Clear anything left over from an earlier shot so we do not hand
        // back an old picture.
        for _ in 0..4 {
            if !self.still_waiting() {
                break;
            }
            self.fetch_pending_still(None)?;
        }

        self.press(code::SHUTTER_HALF)?;
        self.press(code::SHUTTER_FULL)?;
        if self.current(code::FOCUS_MODE) == Some(1) {
            // Manual focus: nothing to wait for.
            sleep(self.timing.click);
        } else {
            // Hold until the camera reports focus, or give up and let go.
            let deadline = Instant::now() + self.timing.focus_timeout;
            loop {
                self.refresh()?;
                if matches!(self.current(code::FOCUS_STATUS), Some(2 | 3 | 6))
                    || self.still_waiting()
                    || Instant::now() >= deadline
                {
                    break;
                }
                sleep(self.timing.poll);
            }
        }
        self.release(code::SHUTTER_FULL)?;
        self.release(code::SHUTTER_HALF)?;

        let mut saved = Vec::new();
        let to_computer = self
            .current(code::SAVE_DESTINATION)
            .is_some_and(|v| v & 0x01 != 0);
        if !to_computer {
            return Ok(saved);
        }
        let deadline = Instant::now() + self.timing.image_timeout;
        loop {
            self.refresh()?;
            // RAW + JPEG arrives as two objects, one after the other.
            while self.still_waiting() && saved.len() < 4 {
                match self.fetch_pending_still(Some(dir))? {
                    Some(path) => saved.push(path),
                    None => break,
                }
            }
            if !saved.is_empty() || Instant::now() >= deadline {
                break;
            }
            sleep(self.timing.poll);
        }
        Ok(saved)
    }
}

/// `dir/name`, or `dir/stem-2.ext` and so on if that already exists.
fn unused_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem}-{n}{ext}")))
        .find(|p| !p.exists())
        .expect("an unused file name exists")
}
