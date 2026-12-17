//! A pretend a6100 that answers PTP operations the way the real one does.
//!
//! Its property list (codes, data types, value lists) follows a listing taken
//! from a real ILCE-6100 in PC Remote mode. It powers the app's demo mode and
//! lets the whole control path be tested without a camera on the desk.

use std::sync::{Arc, Mutex};

use crate::codec::{Reader, Value, Writer, dt};
use crate::error::Result;
use crate::props::{F_NUMBERS, ISO_AUTO, SHUTTER_SPEEDS, code, shutter_raw};
use crate::ptp::{self, DataPhase, Response, Transport, rc};
use crate::sony::{Form, VENDOR_SONY, op};

const RC_NOT_SUPPORTED: u16 = 0x2005;
const RC_INVALID_HANDLE: u16 = 0x2009;
const RC_PROP_NOT_SUPPORTED: u16 = 0x200A;
const RC_ACCESS_DENIED: u16 = 0x200F;
const RC_INVALID_VALUE: u16 = 0x201C;

const HANDLE_CAPTURED_IMAGE: u32 = 0xFFFF_C001;
const HANDLE_LIVE_VIEW: u32 = 0xFFFF_C002;

/// A minimal but valid JPEG (1x1 pixel) standing in for a captured still.
const TINY_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12,
    0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20,
    0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27,
    0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01,
    0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0xFF, 0xC4, 0x00, 0x14,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x54, 0xFF, 0xD9,
];

const ISO_STOPS: &[i64] = &[
    25, 50, 64, 80, 100, 125, 160, 200, 250, 320, 400, 500, 640, 800, 1000, 1250, 1600, 2000, 2500,
    3200, 4000, 5000, 6400, 8000, 10000, 12800, 16000, 20000, 25600, 32000, 40000, 51200, 64000,
    80000, 102400, 128000, 160000, 204800, 256000, 320000, 409600,
];

#[derive(Clone, Debug)]
struct SimProp {
    code: u16,
    datatype: u16,
    get_set: u8,
    is_enabled: u8,
    default: i64,
    current: i64,
    form: Form,
}

/// One operation the host sent, kept so tests can check what went over the
/// wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoggedOp {
    pub opcode: u16,
    pub params: Vec<u32>,
    pub data_out: Vec<u8>,
}

#[derive(Debug)]
struct State {
    props: Vec<SimProp>,
    stills_taken: u32,
    recording: bool,
    log: Vec<LoggedOp>,
    /// Stand-in for the lens: smallest and largest f-number, in hundredths.
    aperture_limits: (i64, i64),
    /// ISO values that can really be selected; the camera lists many more.
    iso_selectable: Vec<i64>,
    /// Largest exposure compensation that can really be selected.
    ev_limit: i64,
    /// Direction the power zoom is being driven in, on bodies that have one.
    zooming: i64,
    model: &'static str,
}

/// Handle for inspecting and poking the simulated camera from outside while
/// a `SonyCamera` owns the transport.
#[derive(Clone)]
pub struct SimHandle(Arc<Mutex<State>>);

pub struct SimCamera(Arc<Mutex<State>>);

fn enumeration(datatype: u16, code: u16, current: i64, values: &[i64]) -> SimProp {
    SimProp {
        code,
        datatype,
        get_set: 0x01,
        is_enabled: 1,
        default: values.first().copied().unwrap_or(0),
        current,
        form: Form::Enum(values.to_vec()),
    }
}

fn range(datatype: u16, code: u16, current: i64, min: i64, max: i64, step: i64) -> SimProp {
    SimProp {
        code,
        datatype,
        get_set: 0x01,
        is_enabled: 1,
        default: min,
        current,
        form: Form::Range { min, max, step },
    }
}

fn button(code: u16) -> SimProp {
    SimProp {
        get_set: 0x81,
        ..enumeration(dt::UINT16, code, 1, &[1, 2])
    }
}

fn read_only(mut p: SimProp) -> SimProp {
    p.get_set = 0x00;
    p.is_enabled = 2;
    p
}

fn a6100_props() -> Vec<SimProp> {
    let mut iso: Vec<i64> = vec![ISO_AUTO];
    iso.extend(ISO_STOPS);
    iso.push(0x0100_0000 | ISO_AUTO);
    iso.extend(ISO_STOPS.iter().map(|v| 0x0100_0000 | v));
    iso.push(0x0200_0000 | ISO_AUTO);
    iso.extend(ISO_STOPS.iter().skip(4).step_by(3).map(|v| 0x0200_0000 | v));

    let mut ev: Vec<i64> = vec![0];
    let positive = [
        5000, 4700, 4500, 4300, 4000, 3700, 3500, 3300, 3000, 2700, 2500, 2300, 2000, 1700, 1500,
        1300, 1000, 700, 500, 300,
    ];
    ev.extend(positive);
    ev.extend(positive.iter().rev().map(|v| -v));

    let flash_ev: Vec<i64> = ev.iter().copied().filter(|v| v.abs() <= 3000).collect();

    vec![
        enumeration(
            dt::UINT8,
            code::COMPRESSION,
            0x03,
            &[1, 2, 3, 4, 16, 19, 20, 18, 32, 35],
        ),
        enumeration(
            dt::UINT16,
            code::WHITE_BALANCE,
            0x0002,
            &[
                2, 4, 0x8011, 0x8010, 6, 0x8001, 0x8002, 0x8003, 0x8004, 0x8030, 0x8012, 0x8020,
                0x8021, 0x8022,
            ],
        ),
        range(dt::UINT16, code::F_NUMBER, 350, 0, 65535, 1),
        read_only_but_listed(enumeration(
            dt::UINT16,
            code::FOCUS_MODE,
            0x8004,
            &[1, 2, 0x8004, 0x8005, 0x8006],
        )),
        read_only_but_listed(enumeration(
            dt::UINT16,
            code::METERING,
            0x8001,
            &[4, 0x8001, 0x8002],
        )),
        read_only(enumeration(
            dt::UINT16,
            code::FLASH_MODE,
            2,
            &[
                2, 1, 4, 3, 5, 0x8001, 0x8003, 0x8031, 0x8032, 0x8041, 0x8042,
            ],
        )),
        enumeration(
            dt::UINT16,
            code::EXPOSURE_PROGRAM,
            0x8053,
            &[
                0x8000, 0x8001, 2, 3, 4, 1, 0x8050, 0x8051, 0x8052, 0x8053, 0x8054, 0xFFFF, 0xFFFF,
                0x8059, 0x805A, 0x805B, 0x805C, 0x8041, 7, 0x8011, 0x8015, 0x8014, 0x8012, 0x8013,
                0x8016, 0x8017, 0x8018,
            ],
        ),
        enumeration(dt::INT16, code::EXPOSURE_COMP, 0, &ev),
        read_only(enumeration(
            dt::UINT16,
            code::DRIVE_MODE,
            1,
            &[
                1, 2, 0x8015, 0x8012, 0x8010, 0x8005, 0x8003, 0x8004, 0x8008, 0x8009,
            ],
        )),
        enumeration(dt::INT16, code::FLASH_COMP, 0, &flash_ev),
        enumeration(dt::UINT8, code::DRO, 0x1F, &[1, 31, 17, 18, 19, 20, 21]),
        enumeration(dt::UINT8, code::IMAGE_SIZE, 1, &[1, 2, 3]),
        range(
            dt::UINT32,
            code::SHUTTER_SPEED,
            shutter_raw(1, 50),
            0,
            0xFFFF_FFFF,
            1,
        ),
        read_only(enumeration(
            dt::UINT8,
            code::BATTERY_INDICATOR,
            15,
            &[1, 2, 3, 8, 9, 10, 4, 12, 5, 13, 6, 14, 7, 15, 16],
        )),
        // Greyed out until white balance is set to "colour temperature".
        SimProp {
            is_enabled: 0,
            current: 0,
            ..range(dt::UINT16, code::COLOR_TEMP, 0, 2500, 9900, 100)
        },
        enumeration(dt::UINT8, code::ASPECT_RATIO, 2, &[1, 2, 4]),
        read_only(enumeration(
            dt::UINT8,
            code::FOCUS_STATUS,
            1,
            &[1, 2, 3, 5, 6, 7],
        )),
        enumeration(dt::UINT32, code::ISO, ISO_AUTO, &iso),
        enumeration(
            dt::UINT16,
            code::PICTURE_EFFECT,
            0x8000,
            &[
                0x8000, 0x8001, 0x8002, 0x8003, 0x8004, 0x8005, 0x8010, 0x8020, 0x8021, 0x8030,
                0x8040, 0x8050, 0x8051, 0x8052, 0x8053, 0x8060,
            ],
        ),
        read_only(range(dt::UINT8, code::MOVIE_STATE, 0, 0, 2, 1)),
        read_only(enumeration(dt::UINT8, code::FEL_INDICATION, 1, &[2, 1])),
        read_only(enumeration(dt::UINT8, code::AEL_INDICATION, 1, &[2, 1])),
        read_only(range(dt::INT8, code::BATTERY_LEVEL, 87, -1, 100, 1)),
        read_only(enumeration(dt::UINT8, code::SENSOR_CROP, 2, &[2, 1])),
        range(dt::UINT8, 0xD212, 0, 0, 15, 1),
        range(dt::UINT8, code::WB_SHIFT_GM, 192, 164, 220, 1),
        range(dt::UINT8, code::WB_SHIFT_AB, 192, 164, 220, 2),
        enumeration(dt::UINT16, code::SAVE_DESTINATION, 0x10, &[1, 0x11, 0x10]),
        enumeration(
            dt::UINT16,
            code::FOCUS_AREA,
            1,
            &[1, 2, 3, 0x101, 0x102, 0x103, 0x104],
        ),
        read_only(enumeration(
            dt::UINT8,
            code::FOCUS_MAGNIFIER_STATUS,
            0,
            &[0, 1, 2],
        )),
        read_only(enumeration(dt::UINT8, code::LIVE_VIEW_EFFECT, 1, &[1, 2])),
        read_only(enumeration(dt::UINT8, code::MF_ADJUST_ENABLED, 0, &[0, 1])),
        read_only(enumeration(dt::UINT8, code::AWBL_INDICATION, 1, &[2, 1])),
        read_only(enumeration(
            dt::UINT8,
            code::LIVE_VIEW_STATUS,
            1,
            &[0, 1, 2],
        )),
        read_only(range(
            dt::UINT32,
            code::PREDICTED_FILE_SIZE,
            0xFFFF_FFFF,
            0,
            0xFFFF_FFFF,
            1,
        )),
        read_only(range(dt::UINT16, code::OBJECT_IN_MEMORY, 0, 0, 65535, 1)),
        button(code::SHUTTER_HALF),
        button(code::SHUTTER_FULL),
        button(code::AEL_BUTTON),
        button(code::FEL_BUTTON),
        button(code::MOVIE_BUTTON),
        button(code::AWBL_BUTTON),
        button(code::RELEASE_LOCK),
        button(code::REQUEST_ONE_SHOT),
        button(code::FOCUS_MAGNIFIER),
        button(code::FOCUS_MAGNIFIER_CANCEL),
        button(code::KEY_UP),
        button(code::KEY_DOWN),
        button(code::KEY_LEFT),
        button(code::KEY_RIGHT),
        button(code::AF_MF_HOLD),
        SimProp {
            get_set: 0x84,
            ..range(dt::INT16, code::FOCUS_NEAR_FAR, 0, -7, 7, 1)
        },
    ]
}

/// The a6100 reports focus mode and metering as "display only" yet accepts
/// changes to them.
fn read_only_but_listed(mut p: SimProp) -> SimProp {
    p.get_set = 0x00;
    p.is_enabled = 2;
    p
}

impl SimCamera {
    /// An a6100 with the 16-50mm kit lens, in manual movie mode.
    pub fn a6100() -> (Self, SimHandle) {
        let state = Arc::new(Mutex::new(State {
            props: a6100_props(),
            stills_taken: 0,
            recording: false,
            log: Vec::new(),
            aperture_limits: (350, 2200),
            iso_selectable: std::iter::once(ISO_AUTO)
                .chain(
                    ISO_STOPS
                        .iter()
                        .copied()
                        .filter(|v| (100..=32000).contains(v)),
                )
                .collect(),
            ev_limit: 2000,
            zooming: 0,
            model: "ILCE-6100",
        }));
        state.lock().unwrap().apply_mode_rules();
        (Self(state.clone()), SimHandle(state))
    }

    /// The same camera with what bodies from about 2020 on add: a power
    /// zoom that can be driven over USB.
    pub fn with_usb_zoom() -> (Self, SimHandle) {
        let (camera, handle) = Self::a6100();
        {
            let mut s = camera.0.lock().unwrap();
            s.model = "ILCE-6100 (simulated USB zoom)";
            s.props.extend([
                read_only(enumeration(dt::UINT8, code::ZOOM_ENABLED, 1, &[0, 1])),
                read_only(range(dt::UINT32, code::ZOOM_SCALE, 1000, 1000, 4000, 100)),
                enumeration(dt::UINT8, code::ZOOM_SETTING, 1, &[1, 3, 4]),
                SimProp {
                    get_set: 0x81,
                    ..range(dt::INT8, code::ZOOM_OPERATION, 0, -1, 1, 1)
                },
            ]);
        }
        (camera, handle)
    }
}

/// The simulated camera the app's demo mode is connected to, so the demo
/// can offer what a real camera has on its body: a mode dial.
static DEMO: Mutex<Option<SimHandle>> = Mutex::new(None);

pub(crate) fn register_demo(handle: SimHandle) {
    *DEMO.lock().unwrap() = Some(handle);
}

/// Turn the demo camera's mode dial. Does nothing without a demo camera.
pub fn turn_demo_dial(program: i64) {
    if let Some(handle) = DEMO.lock().unwrap().as_ref() {
        handle.turn_dial(code::EXPOSURE_PROGRAM, program);
    }
}

impl SimHandle {
    pub fn value(&self, code: u16) -> Option<i64> {
        self.0.lock().unwrap().get(code).map(|p| p.current)
    }

    pub fn log(&self) -> Vec<LoggedOp> {
        self.0.lock().unwrap().log.clone()
    }

    pub fn clear_log(&self) {
        self.0.lock().unwrap().log.clear();
    }

    /// Change a value behind the host's back, as turning a dial would.
    pub fn turn_dial(&self, code: u16, value: i64) {
        let mut s = self.0.lock().unwrap();
        if let Some(p) = s.get_mut(code) {
            p.current = value;
        }
        s.apply_mode_rules();
    }

    pub fn stills_taken(&self) -> u32 {
        self.0.lock().unwrap().stills_taken
    }
}

impl State {
    fn get(&self, code: u16) -> Option<&SimProp> {
        self.props.iter().find(|p| p.code == code)
    }

    fn get_mut(&mut self, code: u16) -> Option<&mut SimProp> {
        self.props.iter_mut().find(|p| p.code == code)
    }

    fn set(&mut self, code: u16, value: i64) {
        if let Some(p) = self.get_mut(code) {
            p.current = value;
        }
    }

    fn value(&self, code: u16) -> i64 {
        self.get(code).map(|p| p.current).unwrap_or(0)
    }

    fn enable(&mut self, code: u16, on: bool) {
        if let Some(p) = self.get_mut(code) {
            p.is_enabled = on as u8;
        }
    }

    /// Grey settings out the way the camera does: by shooting mode and by
    /// what other settings are on.
    fn apply_mode_rules(&mut self) {
        use crate::advice::{Exposure::*, classify};
        let mode = classify(self.value(code::EXPOSURE_PROGRAM));
        let pasm = matches!(mode.exposure, Program | Aperture | Shutter | Manual);
        let movie = mode.is_movie();
        let iso_auto = self.value(code::ISO) & 0x00FF_FFFF == 0x00FF_FFFF;
        let manual_focus = self.value(code::FOCUS_MODE) == 1;

        self.enable(
            code::SHUTTER_SPEED,
            matches!(mode.exposure, Shutter | Manual),
        );
        self.enable(code::F_NUMBER, matches!(mode.exposure, Aperture | Manual));
        self.enable(code::ISO, pasm);
        self.enable(
            code::EXPOSURE_COMP,
            pasm && (mode.exposure != Manual || iso_auto),
        );
        for code in [
            code::WHITE_BALANCE,
            code::WB_SHIFT_AB,
            code::WB_SHIFT_GM,
            code::PICTURE_EFFECT,
        ] {
            self.enable(code, pasm);
        }
        self.enable(
            code::DRO,
            pasm && self.value(code::PICTURE_EFFECT) == 0x8000,
        );
        self.enable(
            code::COLOR_TEMP,
            pasm && self.value(code::WHITE_BALANCE) == 0x8012,
        );
        self.enable(code::FOCUS_AREA, pasm && !manual_focus);
        for code in [code::DRIVE_MODE, code::IMAGE_SIZE, code::ASPECT_RATIO] {
            self.enable(code, !movie);
        }
        self.set(code::MF_ADJUST_ENABLED, manual_focus as i64);

        if !pasm {
            self.set(code::ISO, ISO_AUTO);
            self.set(code::EXPOSURE_COMP, 0);
            self.set(code::WHITE_BALANCE, 0x0002);
        }
        if self.value(code::WHITE_BALANCE) != 0x8012 {
            self.set(code::COLOR_TEMP, 0);
        } else if self.value(code::COLOR_TEMP) == 0 {
            self.set(code::COLOR_TEMP, 5500);
        }
    }

    /// Time passing between two reads of the property list.
    fn tick(&mut self) {
        if self.zooming != 0 {
            let scale = (self.value(code::ZOOM_SCALE) + 100 * self.zooming).clamp(1000, 4000);
            self.set(code::ZOOM_SCALE, scale);
        }
    }

    fn device_info(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.u16(100)
            .u32(VENDOR_SONY)
            .u16(100)
            .string("Sony PTP Extensions")
            .u16(0)
            .u16_array(&[
                ptp::op::GET_DEVICE_INFO,
                ptp::op::OPEN_SESSION,
                ptp::op::CLOSE_SESSION,
                ptp::op::GET_OBJECT_INFO,
                ptp::op::GET_OBJECT,
                op::SDIO_CONNECT,
                op::SDIO_GET_EXT_DEVICE_INFO,
                op::SET_VALUE,
                op::CONTROL,
                op::GET_ALL_PROPS,
            ])
            .u16_array(&[0xC201, 0xC202, 0xC203])
            .u16_array(&[])
            .u16_array(&[])
            .u16_array(&[0x3801, 0xB301, 0xB101])
            .string("Sony Corporation")
            .string(self.model)
            .string("1.0")
            .string("00000000000000000000000000000000");
        w.buf
    }

    fn ext_device_info(&self) -> Vec<u8> {
        let (controls, settings): (Vec<u16>, Vec<u16>) = self
            .props
            .iter()
            .map(|p| p.code)
            .partition(|c| (0xD2C0..=0xD2FF).contains(c));
        let mut w = Writer::new();
        // An a6100 answers 2.00 whatever version the host asks for.
        w.u16(200).u16_array(&settings).u16_array(&controls);
        w.buf
    }

    fn all_props(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.u64(self.props.len() as u64);
        for p in &self.props {
            let put = |w: &mut Writer, v: i64| {
                w.value(p.datatype, &Value::Int(v))
                    .expect("simulated types are integers");
            };
            w.u16(p.code).u16(p.datatype).u8(p.get_set).u8(p.is_enabled);
            put(&mut w, p.default);
            put(&mut w, p.current);
            match &p.form {
                Form::None => {
                    w.u8(0);
                }
                Form::Range { min, max, step } => {
                    w.u8(1);
                    put(&mut w, *min);
                    put(&mut w, *max);
                    put(&mut w, *step);
                }
                Form::Enum(items) => {
                    w.u8(2).u16(items.len() as u16);
                    for &v in items {
                        put(&mut w, v);
                    }
                }
            }
        }
        w.buf
    }

    fn accepts(p: &SimProp, value: i64) -> bool {
        match &p.form {
            Form::None => true,
            Form::Range { min, max, .. } => (*min..=*max).contains(&value),
            Form::Enum(items) => items.contains(&value),
        }
    }

    fn set_value(&mut self, code: u16, data: &[u8]) -> u16 {
        let Some(p) = self.get(code).cloned() else {
            return RC_PROP_NOT_SUPPORTED;
        };
        // Exposure values only move by notches on this body.
        let stepped = matches!(
            code,
            code::ISO | code::SHUTTER_SPEED | code::F_NUMBER | code::EXPOSURE_COMP
        );
        let quietly_settable = matches!(code, code::FOCUS_MODE | code::METERING);
        if p.get_set & 0x80 != 0 || stepped || (p.is_enabled != 1 && !quietly_settable) {
            return RC_ACCESS_DENIED;
        }
        let Ok(Value::Int(value)) = Reader::new(data).value(p.datatype) else {
            return RC_INVALID_VALUE;
        };
        if !Self::accepts(&p, value) {
            return RC_INVALID_VALUE;
        }
        self.set(code, value);
        self.apply_mode_rules();
        rc::OK
    }

    fn notch(&mut self, code: u16, notches: i64) {
        // As on a real a6100: exposure compensation moves one notch per
        // command, however many were asked for.
        let notches = if code == code::EXPOSURE_COMP {
            notches.signum()
        } else {
            notches
        };
        let current = self.value(code);
        let walk = |list: &[i64]| -> i64 {
            let at = list.iter().position(|&v| v == current).unwrap_or(0) as i64;
            list[(at + notches).clamp(0, list.len() as i64 - 1) as usize]
        };
        let next = match code {
            code::ISO => walk(&self.iso_selectable),
            code::F_NUMBER => {
                let (min, max) = self.aperture_limits;
                let stops: Vec<i64> = F_NUMBERS
                    .iter()
                    .map(|&f| f as i64)
                    .filter(|f| (min..=max).contains(f))
                    .collect();
                walk(&stops)
            }
            code::SHUTTER_SPEED => {
                let speeds: Vec<i64> = SHUTTER_SPEEDS
                    .iter()
                    .filter(|&&(n, d)| d as u32 <= 4000 * n as u32)
                    // Like the real camera: whole seconds as n/1, fractions
                    // of a second above one second as n/10.
                    .map(|&(n, d)| shutter_raw(n, d))
                    .collect();
                walk(&speeds)
            }
            code::EXPOSURE_COMP => {
                // Third stops: 0, 300, 700, 1000, ...
                let limit = self.ev_limit;
                let thirds: Vec<i64> = (-limit / 1000 * 3..=limit / 1000 * 3)
                    .map(|t: i64| {
                        let (whole, part) = (t.abs() / 3, t.abs() % 3);
                        t.signum() * (whole * 1000 + [0, 300, 700][part as usize])
                    })
                    .collect();
                walk(&thirds)
            }
            _ => return,
        };
        self.set(code, next);
    }

    fn control(&mut self, code: u16, data: &[u8]) -> u16 {
        let Some(p) = self.get(code).cloned() else {
            return RC_PROP_NOT_SUPPORTED;
        };
        match code {
            code::ISO | code::SHUTTER_SPEED | code::F_NUMBER | code::EXPOSURE_COMP => {
                if p.is_enabled != 1 {
                    return RC_ACCESS_DENIED;
                }
                let Some(&byte) = data.first() else {
                    return RC_INVALID_VALUE;
                };
                self.notch(code, byte as i8 as i64);
                self.apply_mode_rules();
                return rc::OK;
            }
            code::FOCUS_NEAR_FAR => {
                if self.value(code::MF_ADJUST_ENABLED) == 0 {
                    return RC_ACCESS_DENIED;
                }
                return match Reader::new(data).value(dt::INT16) {
                    Ok(Value::Int(v)) if (-7..=7).contains(&v) => rc::OK,
                    _ => RC_INVALID_VALUE,
                };
            }
            code::ZOOM_OPERATION => {
                return match Reader::new(data).value(dt::INT8) {
                    Ok(Value::Int(v)) if (-1..=1).contains(&v) => {
                        self.zooming = v;
                        rc::OK
                    }
                    _ => RC_INVALID_VALUE,
                };
            }
            _ => {}
        }
        if p.get_set & 0x80 == 0 {
            return RC_ACCESS_DENIED;
        }
        let down = match Reader::new(data).value(dt::UINT16) {
            Ok(Value::Int(2)) => true,
            Ok(Value::Int(1)) => false,
            _ => return RC_INVALID_VALUE,
        };
        self.set(code, if down { 2 } else { 1 });
        match code {
            code::SHUTTER_HALF => {
                let autofocus = self.value(code::FOCUS_MODE) != 1;
                self.set(code::FOCUS_STATUS, if down && autofocus { 2 } else { 1 });
            }
            code::SHUTTER_FULL if down => {
                self.stills_taken += 1;
                if self.value(code::SAVE_DESTINATION) & 0x01 != 0 {
                    self.set(code::OBJECT_IN_MEMORY, 0x8001);
                }
            }
            code::MOVIE_BUTTON if down => {
                self.recording = !self.recording;
                self.set(code::MOVIE_STATE, self.recording as i64);
            }
            code::AEL_BUTTON if down => {
                let locked = self.value(code::AEL_INDICATION) == 2;
                self.set(code::AEL_INDICATION, if locked { 1 } else { 2 });
            }
            code::AWBL_BUTTON if down => {
                let locked = self.value(code::AWBL_INDICATION) == 2;
                self.set(code::AWBL_INDICATION, if locked { 1 } else { 2 });
            }
            _ => {}
        }
        rc::OK
    }

    fn object_info(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.u32(0x0001_0001) // storage
            .u16(0x3801) // JPEG
            .u16(0)
            .u32(TINY_JPEG.len() as u32)
            .u16(0)
            .u32(0)
            .u32(0)
            .u32(0)
            .u32(1)
            .u32(1)
            .u32(24)
            .u32(0)
            .u16(0)
            .u32(0)
            .u32(0)
            .string(&format!("DSC{:05}.JPG", self.stills_taken))
            .string("")
            .string("")
            .string("");
        w.buf
    }
}

impl Transport for SimCamera {
    fn transact(&mut self, opcode: u16, params: &[u32], data: DataPhase<'_>) -> Result<Response> {
        let mut s = self.0.lock().unwrap();
        let data_out = match data {
            DataPhase::Out(d) => d.to_vec(),
            _ => Vec::new(),
        };
        s.log.push(LoggedOp {
            opcode,
            params: params.to_vec(),
            data_out: data_out.clone(),
        });
        let param = |i: usize| params.get(i).copied().unwrap_or(0);
        let (code, data) = match opcode {
            ptp::op::GET_DEVICE_INFO => (rc::OK, s.device_info()),
            ptp::op::OPEN_SESSION | ptp::op::CLOSE_SESSION => (rc::OK, Vec::new()),
            op::SDIO_CONNECT => (rc::OK, vec![0; 8]),
            op::SDIO_GET_EXT_DEVICE_INFO => (rc::OK, s.ext_device_info()),
            op::GET_ALL_PROPS => {
                s.tick();
                (rc::OK, s.all_props())
            }
            op::SET_VALUE => (s.set_value(param(0) as u16, &data_out), Vec::new()),
            op::CONTROL => (s.control(param(0) as u16, &data_out), Vec::new()),
            ptp::op::GET_OBJECT_INFO | ptp::op::GET_OBJECT => match param(0) {
                HANDLE_CAPTURED_IMAGE if s.value(code::OBJECT_IN_MEMORY) >= 0x8000 => {
                    if opcode == ptp::op::GET_OBJECT {
                        s.set(code::OBJECT_IN_MEMORY, 0);
                        (rc::OK, TINY_JPEG.to_vec())
                    } else {
                        (rc::OK, s.object_info())
                    }
                }
                // The simulator has no live view on purpose: nothing in
                // AlphaControl may ever ask for it.
                HANDLE_LIVE_VIEW => (RC_ACCESS_DENIED, Vec::new()),
                _ => (RC_INVALID_HANDLE, Vec::new()),
            },
            _ => (RC_NOT_SUPPORTED, Vec::new()),
        };
        Ok(Response {
            code,
            params: Vec::new(),
            data,
        })
    }

    fn describe(&self) -> String {
        "Simulated camera".into()
    }
}
