//! What each camera property means: its name, how to show its values and how
//! it can be changed.
//!
//! Codes and value tables are protocol facts taken from Sony's PTP extension
//! as documented by libgphoto2 (camlibs/ptp2) and checked against a property
//! listing of a real ILCE-6100.

use serde::Serialize;

use crate::codec::dt;
use crate::sony::{Form, PropDesc, PROTOCOL_V3};

pub mod code {
    pub const COMPRESSION: u16 = 0x5004;
    pub const WHITE_BALANCE: u16 = 0x5005;
    pub const F_NUMBER: u16 = 0x5007;
    pub const FOCUS_MODE: u16 = 0x500A;
    pub const METERING: u16 = 0x500B;
    pub const FLASH_MODE: u16 = 0x500C;
    pub const EXPOSURE_PROGRAM: u16 = 0x500E;
    pub const EXPOSURE_COMP: u16 = 0x5010;
    pub const DRIVE_MODE: u16 = 0x5013;
    pub const FLASH_COMP: u16 = 0xD200;
    pub const DRO: u16 = 0xD201;
    pub const IMAGE_SIZE: u16 = 0xD203;
    pub const SHUTTER_SPEED: u16 = 0xD20D;
    pub const BATTERY_INDICATOR: u16 = 0xD20E;
    pub const COLOR_TEMP: u16 = 0xD20F;
    pub const WB_SHIFT_GM: u16 = 0xD210;
    pub const ASPECT_RATIO: u16 = 0xD211;
    pub const FOCUS_STATUS: u16 = 0xD213;
    /// libgphoto2 calls this "Zoom"; Sony's own name is "predicted maximum
    /// file size". It has nothing to do with the lens.
    pub const PREDICTED_FILE_SIZE: u16 = 0xD214;
    pub const OBJECT_IN_MEMORY: u16 = 0xD215;
    pub const AEL_INDICATION: u16 = 0xD217;
    pub const BATTERY_LEVEL: u16 = 0xD218;
    pub const SENSOR_CROP: u16 = 0xD219;
    pub const PICTURE_EFFECT: u16 = 0xD21B;
    pub const WB_SHIFT_AB: u16 = 0xD21C;
    pub const MOVIE_STATE: u16 = 0xD21D;
    pub const ISO: u16 = 0xD21E;
    pub const FEL_INDICATION: u16 = 0xD21F;
    pub const LIVE_VIEW_STATUS: u16 = 0xD221;
    pub const SAVE_DESTINATION: u16 = 0xD222;
    pub const FOCUS_AREA: u16 = 0xD22C;
    pub const FOCUS_MAGNIFIER_STATUS: u16 = 0xD22D;
    pub const LIVE_VIEW_EFFECT: u16 = 0xD231;
    pub const MF_ADJUST_ENABLED: u16 = 0xD235;
    pub const AF_MF_HOLD_ENABLED: u16 = 0xD236;
    pub const PICTURE_PROFILE: u16 = 0xD23F;
    pub const CREATIVE_STYLE: u16 = 0xD240;
    pub const MOVIE_FORMAT: u16 = 0xD241;
    pub const MOVIE_SETTING: u16 = 0xD242;
    pub const MEDIA_STATUS: u16 = 0xD248;
    pub const MEDIA_SHOTS_LEFT: u16 = 0xD249;
    pub const MEDIA_TIME_LEFT: u16 = 0xD24A;
    pub const AWBL_INDICATION: u16 = 0xD24E;
    pub const INTERVAL_REC: u16 = 0xD24F;
    pub const OVERHEAT: u16 = 0xD251;
    pub const JPEG_QUALITY: u16 = 0xD252;
    pub const FILE_FORMAT: u16 = 0xD253;
    pub const AF_TRACKING_SENSITIVITY: u16 = 0xD255;
    pub const PRIORITY_MODE: u16 = 0xD25A;
    pub const ZOOM_ENABLED: u16 = 0xD25B;
    pub const ZOOM_SCALE: u16 = 0xD25C;
    pub const ZOOM_SETTING: u16 = 0xD25F;
    pub const ZOOM_TYPE: u16 = 0xD260;
    pub const WIRELESS_FLASH: u16 = 0xD262;
    pub const RED_EYE: u16 = 0xD263;

    // Controls: things you press rather than set.
    pub const SHUTTER_HALF: u16 = 0xD2C1;
    pub const SHUTTER_FULL: u16 = 0xD2C2;
    pub const AEL_BUTTON: u16 = 0xD2C3;
    pub const RELEASE_LOCK: u16 = 0xD2C5;
    pub const REQUEST_ONE_SHOT: u16 = 0xD2C7;
    pub const MOVIE_BUTTON: u16 = 0xD2C8;
    pub const FEL_BUTTON: u16 = 0xD2C9;
    pub const FOCUS_MAGNIFIER: u16 = 0xD2CB;
    pub const FOCUS_MAGNIFIER_CANCEL: u16 = 0xD2CC;
    pub const KEY_UP: u16 = 0xD2CD;
    pub const KEY_DOWN: u16 = 0xD2CE;
    pub const KEY_LEFT: u16 = 0xD2CF;
    pub const KEY_RIGHT: u16 = 0xD2D0;
    pub const FOCUS_NEAR_FAR: u16 = 0xD2D1;
    pub const AF_MF_HOLD: u16 = 0xD2D2;
    pub const AWBL_BUTTON: u16 = 0xD2D9;
    /// Power zoom: +1 towards tele, -1 towards wide, 0 stops. Bodies from
    /// about 2020 on have it; the a6100 does not.
    pub const ZOOM_OPERATION: u16 = 0xD2DD;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Exposure,
    Color,
    Focus,
    Zoom,
    Image,
    Status,
    Control,
    Other,
}

type Table = &'static [(i64, &'static str)];

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    FNumber,
    Shutter,
    Iso,
    /// Thousandths of an EV.
    Ev,
    Kelvin,
    Percent,
    /// White balance fine-tune along amber-blue, centred on 192.
    ShiftAb,
    /// White balance fine-tune along green-magenta, centred on 192.
    ShiftGm,
    /// Zoom magnification times 1000.
    ZoomScale,
    Bytes,
    Seconds,
    Table(Table),
    Raw,
}

/// How a stepped property orders its values, so we know which way to nudge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOrder {
    /// A positive step moves to the next entry of the camera's own list.
    EnumIndex,
    /// A positive step moves to the next larger value.
    Value,
    /// A positive step closes the aperture (larger f-number).
    FNumber,
    /// A positive step shortens the exposure.
    Shutter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetMethod {
    /// Write the value in one go.
    Direct,
    /// Older bodies (the a6100 among them) only accept "n notches up/down".
    Step(StepOrder),
    /// Pressed and released, not set.
    Button,
    ReadOnly,
}

#[derive(Clone, Copy, Debug)]
pub struct PropMeta {
    pub code: u16,
    pub key: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub kind: Kind,
    pub set: SetMethod,
}

const fn meta(
    code: u16,
    key: &'static str,
    name: &'static str,
    group: Group,
    kind: Kind,
    set: SetMethod,
) -> PropMeta {
    PropMeta {
        code,
        key,
        name,
        group,
        kind,
        set,
    }
}

const WHITE_BALANCE: Table = &[
    (0x0002, "Auto"),
    (0x0004, "Daylight"),
    (0x8011, "Shade"),
    (0x8010, "Cloudy"),
    (0x0006, "Incandescent"),
    (0x8001, "Fluorescent: warm white"),
    (0x8002, "Fluorescent: cool white"),
    (0x8003, "Fluorescent: day white"),
    (0x8004, "Fluorescent: daylight"),
    (0x0007, "Flash"),
    (0x8030, "Underwater auto"),
    (0x8012, "Colour temperature"),
    (0x8020, "Custom 1"),
    (0x8021, "Custom 2"),
    (0x8022, "Custom 3"),
    (0x8023, "Custom"),
];

const FOCUS_MODE: Table = &[
    (0x0001, "MF"),
    (0x0002, "AF-S"),
    (0x8004, "AF-C"),
    (0x8005, "AF-A"),
    (0x8006, "DMF"),
];

const METERING: Table = &[
    (0x0001, "Average"),
    (0x0002, "Center-weighted"),
    (0x0003, "Multi-spot"),
    (0x0004, "Spot"),
    (0x8001, "Multi"),
    (0x8002, "Center"),
    (0x8003, "Entire screen average"),
    (0x8004, "Spot: standard"),
    (0x8005, "Spot: large"),
    (0x8006, "Highlight"),
];

const FLASH_MODE: Table = &[
    (0x0001, "Auto"),
    (0x0002, "Off"),
    (0x0003, "Fill"),
    (0x0004, "Red-eye auto"),
    (0x0005, "Red-eye fill"),
    (0x8001, "Slow sync"),
    (0x8003, "Rear sync"),
    (0x8004, "Wireless"),
    (0x8021, "HSS auto"),
    (0x8022, "HSS fill"),
    (0x8024, "HSS wireless"),
    (0x8031, "Slow sync, red-eye on"),
    (0x8032, "Slow sync, red-eye off"),
    (0x8041, "Slow sync, wireless"),
    (0x8042, "Rear sync, wireless"),
];

const EXPOSURE_PROGRAM: Table = &[
    (0x0001, "M"),
    (0x0002, "P"),
    (0x0003, "A"),
    (0x0004, "S"),
    (0x0007, "Portrait"),
    (0x8000, "Intelligent Auto"),
    (0x8001, "Superior Auto"),
    (0x8011, "Sports action"),
    (0x8012, "Sunset"),
    (0x8013, "Night scene"),
    (0x8014, "Landscape"),
    (0x8015, "Macro"),
    (0x8016, "Hand-held twilight"),
    (0x8017, "Night portrait"),
    (0x8018, "Anti motion blur"),
    (0x8041, "Sweep panorama"),
    (0x8050, "Movie (P)"),
    (0x8051, "Movie (A)"),
    (0x8052, "Movie (S)"),
    (0x8053, "Movie (M)"),
    (0x8054, "Movie (auto)"),
    (0x8059, "S&Q movie (P)"),
    (0x805A, "S&Q movie (A)"),
    (0x805B, "S&Q movie (S)"),
    (0x805C, "S&Q movie (M)"),
    (0x805D, "S&Q movie (auto)"),
    (0x8019, "Pet"),
    (0x801A, "Gourmet"),
    (0x801B, "Fireworks"),
    (0x801C, "High sensitivity"),
    (0x8020, "Memory recall"),
    (0x8040, "3D sweep panorama"),
    (0x8060, "Intelligent Auto, flash off"),
    (0x8070, "Picture effect"),
    (0x8080, "High frame rate (P)"),
    (0x8081, "High frame rate (A)"),
    (0x8082, "High frame rate (S)"),
    (0x8083, "High frame rate (M)"),
    (0x8084, "S&Q (P)"),
    (0x8085, "S&Q (A)"),
    (0x8086, "S&Q (S)"),
    (0x8087, "S&Q (M)"),
];

const DRIVE_MODE: Table = &[
    (0x0001, "Single"),
    (0x0002, "Continuous: Hi"),
    (0x8010, "Continuous: Hi+"),
    (0x8012, "Continuous: Lo"),
    (0x8013, "Continuous"),
    (0x8014, "Continuous: speed priority"),
    (0x8015, "Continuous: Mid"),
    (0x8003, "Self-timer 5s"),
    (0x8004, "Self-timer 10s"),
    (0x8005, "Self-timer 2s"),
    (0x8008, "Self-timer 10s, 3 shots"),
    (0x8009, "Self-timer 10s, 5 shots"),
    (0x800C, "Self-timer 5s, 3 shots"),
    (0x800D, "Self-timer 5s, 5 shots"),
    (0x800E, "Self-timer 2s, 3 shots"),
    (0x800F, "Self-timer 2s, 5 shots"),
    (0x8018, "WB bracket: Lo"),
    (0x8028, "WB bracket: Hi"),
    (0x8019, "DRO bracket: Lo"),
    (0x8029, "DRO bracket: Hi"),
];

const DRO: Table = &[
    (0x01, "Off"),
    (0x02, "DRO"),
    (0x10, "DRO+"),
    (0x11, "DRO Lv1"),
    (0x12, "DRO Lv2"),
    (0x13, "DRO Lv3"),
    (0x14, "DRO Lv4"),
    (0x15, "DRO Lv5"),
    (0x1F, "DRO Auto"),
    (0x20, "HDR Auto"),
    (0x21, "HDR 1.0 EV"),
    (0x22, "HDR 2.0 EV"),
    (0x23, "HDR 3.0 EV"),
    (0x24, "HDR 4.0 EV"),
    (0x25, "HDR 5.0 EV"),
    (0x26, "HDR 6.0 EV"),
];

const PICTURE_EFFECT: Table = &[
    (0x8000, "Off"),
    (0x8001, "Toy camera: normal"),
    (0x8002, "Toy camera: cool"),
    (0x8003, "Toy camera: warm"),
    (0x8004, "Toy camera: green"),
    (0x8005, "Toy camera: magenta"),
    (0x8010, "Pop colour"),
    (0x8020, "Posterization: B/W"),
    (0x8021, "Posterization: colour"),
    (0x8030, "Retro photo"),
    (0x8040, "Soft high-key"),
    (0x8050, "Partial colour: red"),
    (0x8051, "Partial colour: green"),
    (0x8052, "Partial colour: blue"),
    (0x8053, "Partial colour: yellow"),
    (0x8060, "High contrast mono"),
    (0x8070, "Soft focus: low"),
    (0x8071, "Soft focus: mid"),
    (0x8072, "Soft focus: high"),
    (0x8080, "HDR painting: low"),
    (0x8081, "HDR painting: mid"),
    (0x8082, "HDR painting: high"),
    (0x8090, "Rich-tone mono"),
    (0x80A0, "Miniature: auto"),
    (0x80A1, "Miniature: top"),
    (0x80A2, "Miniature: middle (horizontal)"),
    (0x80A3, "Miniature: bottom"),
    (0x80A4, "Miniature: right"),
    (0x80A5, "Miniature: middle (vertical)"),
    (0x80A6, "Miniature: left"),
    (0x80B0, "Watercolour"),
    (0x80C0, "Illustration: low"),
    (0x80C1, "Illustration: mid"),
    (0x80C2, "Illustration: high"),
];

const CREATIVE_STYLE: Table = &[
    (0x01, "Standard"),
    (0x02, "Vivid"),
    (0x03, "Portrait"),
    (0x04, "Landscape"),
    (0x05, "Sunset"),
    (0x06, "Black & white"),
    (0x07, "Light"),
    (0x08, "Neutral"),
    (0x09, "Clear"),
    (0x0A, "Deep"),
    (0x0B, "Night scene"),
    (0x0C, "Autumn leaves"),
    (0x0D, "Sepia"),
    (0x0E, "Custom 1"),
    (0x0F, "Custom 2"),
    (0x10, "Custom 3"),
    (0x11, "Custom 4"),
    (0x12, "Custom 5"),
    (0x13, "Custom 6"),
];

const PICTURE_PROFILE: Table = &[
    (0x00, "Off"),
    (0x01, "PP1"),
    (0x02, "PP2"),
    (0x03, "PP3"),
    (0x04, "PP4"),
    (0x05, "PP5"),
    (0x06, "PP6"),
    (0x07, "PP7"),
    (0x08, "PP8"),
    (0x09, "PP9"),
    (0x0A, "PP10"),
    (0x0B, "PP11"),
];

const MOVIE_FORMAT: Table = &[
    (0x03, "AVCHD"),
    (0x08, "XAVC S 4K"),
    (0x09, "XAVC S HD"),
    (0x0A, "XAVC HS 8K"),
    (0x0B, "XAVC HS 4K"),
    (0x0C, "XAVC S 4K"),
    (0x0D, "XAVC S HD"),
    (0x0E, "XAVC S-I 4K"),
    (0x0F, "XAVC S-I HD"),
];

const MOVIE_SETTING: Table = &[
    (0x01, "60p 50M"),
    (0x02, "30p 50M"),
    (0x03, "24p 50M"),
    (0x06, "60i 24M (FX)"),
    (0x08, "60i 17M (FH)"),
    (0x18, "60p 25M"),
    (0x1A, "30p 16M"),
    (0x1C, "120p 100M"),
    (0x1E, "120p 60M"),
    (0x20, "30p 100M"),
    (0x22, "24p 100M"),
    (0x23, "30p 60M"),
    (0x25, "24p 60M"),
];

const JPEG_QUALITY: Table = &[
    (0x01, "Extra fine"),
    (0x02, "Fine"),
    (0x03, "Standard"),
    (0x04, "Light"),
];

const FILE_FORMAT: Table = &[
    (0x01, "RAW"),
    (0x02, "RAW + JPEG"),
    (0x03, "JPEG"),
    (0x04, "RAW + HEIF"),
    (0x05, "HEIF"),
];

const ZOOM_SETTING: Table = &[
    (0x01, "Optical zoom only"),
    (0x02, "Smart zoom"),
    (0x03, "Clear Image Zoom"),
    (0x04, "Digital zoom"),
];

const ZOOM_TYPE: Table = &[
    (0x01, "Optical"),
    (0x02, "Smart"),
    (0x03, "Clear Image"),
    (0x04, "Digital"),
];

const AF_TRACKING: Table = &[
    (0x01, "1 (locked on)"),
    (0x02, "2"),
    (0x03, "3 (standard)"),
    (0x04, "4"),
    (0x05, "5 (responsive)"),
];

const OVERHEAT: Table = &[
    (0x00, "Normal"),
    (0x01, "Getting hot"),
    (0x02, "Overheating"),
];

const MEDIA_STATUS: Table = &[(0x00, "OK"), (0x01, "No card"), (0x02, "Card error")];

const OFF_ON_0_1: Table = &[(0, "Off"), (1, "On")];
const DISABLED_ENABLED: Table = &[(0, "Not available"), (1, "Available")];

const IMAGE_SIZE: Table = &[(1, "Large"), (2, "Medium"), (3, "Small")];
const ASPECT_RATIO: Table = &[(1, "3:2"), (2, "16:9"), (3, "4:3"), (4, "1:1")];

const COMPRESSION: Table = &[
    (0x01, "JPEG: light"),
    (0x02, "JPEG: standard"),
    (0x03, "JPEG: fine"),
    (0x04, "JPEG: extra fine"),
    (0x10, "RAW"),
    (0x11, "RAW + JPEG: light"),
    (0x12, "RAW + JPEG: standard"),
    (0x13, "RAW + JPEG: fine"),
    (0x14, "RAW + JPEG: extra fine"),
];

const FOCUS_AREA: Table = &[
    (0x001, "Wide"),
    (0x002, "Zone"),
    (0x003, "Center"),
    (0x101, "Flexible spot: S"),
    (0x102, "Flexible spot: M"),
    (0x103, "Flexible spot: L"),
    (0x104, "Expand flexible spot"),
    (0x201, "Tracking: wide"),
    (0x202, "Tracking: zone"),
    (0x203, "Tracking: center"),
    (0x204, "Tracking: flexible spot S"),
    (0x205, "Tracking: flexible spot M"),
    (0x206, "Tracking: flexible spot L"),
    (0x207, "Tracking: expand flexible spot"),
];

const SAVE_DESTINATION: Table = &[
    (0x01, "Computer only"),
    (0x10, "Camera card only"),
    (0x11, "Computer + camera card"),
];

const FOCUS_STATUS: Table = &[
    (1, "Idle"),
    (2, "Focused"),
    (3, "Not focused"),
    (5, "Tracking"),
    (6, "Tracking, focused"),
    (7, "Tracking, not focused"),
];

const MOVIE_STATE: Table = &[(0, "Standby"), (1, "Recording"), (2, "Cannot record")];
const LOCK: Table = &[(1, "Off"), (2, "Locked")];
const OFF_ON_1_2: Table = &[(1, "Off"), (2, "On")];
const ON_OFF_1_2: Table = &[(1, "On"), (2, "Off")];
const NO_YES: Table = &[(0, "No"), (1, "Yes")];
const LIVE_VIEW_STATUS: Table = &[(0, "Unavailable"), (1, "Available"), (2, "Unavailable")];
const PRIORITY: Table = &[(0, "Camera"), (1, "Computer")];

use Group::*;
use SetMethod::*;

/// Everything we know by name. Properties the camera reports that are not in
/// this list still show up, labelled by their code.
pub const REGISTRY: &[PropMeta] = &[
    // Exposure
    meta(
        code::EXPOSURE_PROGRAM,
        "program",
        "Shooting mode",
        Exposure,
        Kind::Table(EXPOSURE_PROGRAM),
        ReadOnly,
    ),
    meta(
        code::SHUTTER_SPEED,
        "shutter",
        "Shutter speed",
        Exposure,
        Kind::Shutter,
        Step(StepOrder::Shutter),
    ),
    meta(
        code::F_NUMBER,
        "fnumber",
        "Aperture",
        Exposure,
        Kind::FNumber,
        Step(StepOrder::FNumber),
    ),
    meta(
        code::ISO,
        "iso",
        "ISO",
        Exposure,
        Kind::Iso,
        Step(StepOrder::EnumIndex),
    ),
    meta(
        code::EXPOSURE_COMP,
        "expcomp",
        "Exposure compensation",
        Exposure,
        Kind::Ev,
        Step(StepOrder::Value),
    ),
    meta(
        code::METERING,
        "metering",
        "Metering",
        Exposure,
        Kind::Table(METERING),
        Direct,
    ),
    meta(
        code::DRO,
        "dro",
        "D-Range Optimizer",
        Exposure,
        Kind::Table(DRO),
        Direct,
    ),
    meta(
        code::FLASH_MODE,
        "flash",
        "Flash mode",
        Exposure,
        Kind::Table(FLASH_MODE),
        Direct,
    ),
    meta(
        code::FLASH_COMP,
        "flashcomp",
        "Flash compensation",
        Exposure,
        Kind::Ev,
        Direct,
    ),
    // Colour
    meta(
        code::WHITE_BALANCE,
        "wb",
        "White balance",
        Color,
        Kind::Table(WHITE_BALANCE),
        Direct,
    ),
    meta(
        code::COLOR_TEMP,
        "colortemp",
        "Colour temperature",
        Color,
        Kind::Kelvin,
        Direct,
    ),
    meta(
        code::WB_SHIFT_AB,
        "wbshiftab",
        "WB shift A-B",
        Color,
        Kind::ShiftAb,
        Direct,
    ),
    meta(
        code::WB_SHIFT_GM,
        "wbshiftgm",
        "WB shift G-M",
        Color,
        Kind::ShiftGm,
        Direct,
    ),
    meta(
        code::PICTURE_EFFECT,
        "pictureeffect",
        "Picture effect",
        Color,
        Kind::Table(PICTURE_EFFECT),
        Direct,
    ),
    meta(
        code::CREATIVE_STYLE,
        "creativestyle",
        "Creative style",
        Color,
        Kind::Table(CREATIVE_STYLE),
        Direct,
    ),
    meta(
        code::PICTURE_PROFILE,
        "pictureprofile",
        "Picture profile",
        Color,
        Kind::Table(PICTURE_PROFILE),
        Direct,
    ),
    // Focus
    meta(
        code::FOCUS_MODE,
        "focusmode",
        "Focus mode",
        Focus,
        Kind::Table(FOCUS_MODE),
        Direct,
    ),
    meta(
        code::FOCUS_AREA,
        "focusarea",
        "Focus area",
        Focus,
        Kind::Table(FOCUS_AREA),
        Direct,
    ),
    meta(
        code::AF_TRACKING_SENSITIVITY,
        "aftracking",
        "AF tracking sensitivity",
        Focus,
        Kind::Table(AF_TRACKING),
        Direct,
    ),
    meta(
        code::FOCUS_STATUS,
        "focusstatus",
        "Focus status",
        Status,
        Kind::Table(FOCUS_STATUS),
        ReadOnly,
    ),
    meta(
        code::MF_ADJUST_ENABLED,
        "mfadjust",
        "Manual focus adjust available",
        Status,
        Kind::Table(NO_YES),
        ReadOnly,
    ),
    // Stills
    meta(
        code::DRIVE_MODE,
        "drive",
        "Drive mode",
        Image,
        Kind::Table(DRIVE_MODE),
        Direct,
    ),
    meta(
        code::COMPRESSION,
        "quality",
        "Still quality",
        Image,
        Kind::Table(COMPRESSION),
        Direct,
    ),
    meta(
        code::IMAGE_SIZE,
        "imagesize",
        "Still size",
        Image,
        Kind::Table(IMAGE_SIZE),
        Direct,
    ),
    meta(
        code::ASPECT_RATIO,
        "aspect",
        "Still aspect ratio",
        Image,
        Kind::Table(ASPECT_RATIO),
        Direct,
    ),
    meta(
        code::SAVE_DESTINATION,
        "savedest",
        "Save stills to",
        Image,
        Kind::Table(SAVE_DESTINATION),
        Direct,
    ),
    meta(
        code::FILE_FORMAT,
        "fileformat",
        "Still file format",
        Image,
        Kind::Table(FILE_FORMAT),
        Direct,
    ),
    meta(
        code::JPEG_QUALITY,
        "jpegquality",
        "JPEG quality",
        Image,
        Kind::Table(JPEG_QUALITY),
        Direct,
    ),
    meta(
        code::RED_EYE,
        "redeye",
        "Red-eye reduction",
        Image,
        Kind::Table(OFF_ON_0_1),
        Direct,
    ),
    meta(
        code::WIRELESS_FLASH,
        "wirelessflash",
        "Wireless flash",
        Image,
        Kind::Table(OFF_ON_0_1),
        Direct,
    ),
    meta(
        code::MOVIE_FORMAT,
        "movieformat",
        "Movie file format",
        Image,
        Kind::Table(MOVIE_FORMAT),
        Direct,
    ),
    meta(
        code::MOVIE_SETTING,
        "moviesetting",
        "Movie record setting",
        Image,
        Kind::Table(MOVIE_SETTING),
        Direct,
    ),
    meta(
        code::SENSOR_CROP,
        "sensorcrop",
        "APS-C / Super 35 crop",
        Image,
        Kind::Table(OFF_ON_1_2),
        ReadOnly,
    ),
    meta(
        code::LIVE_VIEW_EFFECT,
        "lveffect",
        "Setting effect on display",
        Image,
        Kind::Table(ON_OFF_1_2),
        ReadOnly,
    ),
    // Status
    meta(
        code::BATTERY_LEVEL,
        "battery",
        "Battery",
        Status,
        Kind::Percent,
        ReadOnly,
    ),
    meta(
        code::BATTERY_INDICATOR,
        "batteryicon",
        "Battery indicator",
        Status,
        Kind::Raw,
        ReadOnly,
    ),
    meta(
        code::MOVIE_STATE,
        "recstate",
        "Movie recording",
        Status,
        Kind::Table(MOVIE_STATE),
        ReadOnly,
    ),
    meta(
        code::AEL_INDICATION,
        "ael",
        "AE lock",
        Status,
        Kind::Table(LOCK),
        ReadOnly,
    ),
    meta(
        code::FEL_INDICATION,
        "fel",
        "Flash exposure lock",
        Status,
        Kind::Table(LOCK),
        ReadOnly,
    ),
    meta(
        code::AWBL_INDICATION,
        "awbl",
        "AWB lock",
        Status,
        Kind::Table(LOCK),
        ReadOnly,
    ),
    meta(
        code::LIVE_VIEW_STATUS,
        "lvstatus",
        "USB live view",
        Status,
        Kind::Table(LIVE_VIEW_STATUS),
        ReadOnly,
    ),
    meta(
        code::FOCUS_MAGNIFIER_STATUS,
        "magnifier",
        "Focus magnifier",
        Status,
        Kind::Raw,
        ReadOnly,
    ),
    meta(
        code::PREDICTED_FILE_SIZE,
        "maxfilesize",
        "Largest expected still file",
        Status,
        Kind::Bytes,
        ReadOnly,
    ),
    meta(
        code::OBJECT_IN_MEMORY,
        "pending",
        "Stills waiting for download",
        Status,
        Kind::Raw,
        ReadOnly,
    ),
    meta(
        code::PRIORITY_MODE,
        "priority",
        "Settings priority",
        Status,
        Kind::Table(PRIORITY),
        Direct,
    ),
    meta(
        code::AF_MF_HOLD_ENABLED,
        "afmfholdenabled",
        "AF/MF hold available",
        Status,
        Kind::Table(NO_YES),
        ReadOnly,
    ),
    meta(
        code::OVERHEAT,
        "overheat",
        "Temperature",
        Status,
        Kind::Table(OVERHEAT),
        ReadOnly,
    ),
    meta(
        code::MEDIA_STATUS,
        "media",
        "Memory card",
        Status,
        Kind::Table(MEDIA_STATUS),
        ReadOnly,
    ),
    meta(
        code::MEDIA_SHOTS_LEFT,
        "shotsleft",
        "Stills left on card",
        Status,
        Kind::Raw,
        ReadOnly,
    ),
    meta(
        code::MEDIA_TIME_LEFT,
        "timeleft",
        "Recording time left",
        Status,
        Kind::Seconds,
        ReadOnly,
    ),
    meta(
        code::INTERVAL_REC,
        "intervalrec",
        "Interval shooting",
        Image,
        Kind::Table(OFF_ON_1_2),
        Direct,
    ),
    // Zoom
    meta(
        code::ZOOM_ENABLED,
        "zoomenabled",
        "Zoom over USB",
        Zoom,
        Kind::Table(DISABLED_ENABLED),
        ReadOnly,
    ),
    meta(
        code::ZOOM_SCALE,
        "zoomscale",
        "Zoom",
        Zoom,
        Kind::ZoomScale,
        ReadOnly,
    ),
    meta(
        code::ZOOM_SETTING,
        "zoomsetting",
        "Zoom range",
        Zoom,
        Kind::Table(ZOOM_SETTING),
        Direct,
    ),
    meta(
        code::ZOOM_TYPE,
        "zoomtype",
        "Zoom in use",
        Zoom,
        Kind::Table(ZOOM_TYPE),
        ReadOnly,
    ),
    // Controls
    meta(
        code::SHUTTER_HALF,
        "s1",
        "Shutter half-press",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::SHUTTER_FULL,
        "s2",
        "Shutter release",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::AEL_BUTTON,
        "aelbutton",
        "AEL button",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::FEL_BUTTON,
        "felbutton",
        "FEL button",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::AWBL_BUTTON,
        "awblbutton",
        "AWB lock button",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::MOVIE_BUTTON,
        "moviebutton",
        "Movie button",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::RELEASE_LOCK,
        "releaselock",
        "Release lock",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::REQUEST_ONE_SHOT,
        "oneshot",
        "Request one shot",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::FOCUS_MAGNIFIER,
        "magnify",
        "Focus magnifier button",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::FOCUS_MAGNIFIER_CANCEL,
        "magnifycancel",
        "Focus magnifier cancel",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(code::KEY_UP, "keyup", "Up key", Control, Kind::Raw, Button),
    meta(
        code::KEY_DOWN,
        "keydown",
        "Down key",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::KEY_LEFT,
        "keyleft",
        "Left key",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::KEY_RIGHT,
        "keyright",
        "Right key",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::AF_MF_HOLD,
        "afmfhold",
        "AF/MF hold",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::FOCUS_NEAR_FAR,
        "nearfar",
        "Manual focus near/far",
        Control,
        Kind::Raw,
        Button,
    ),
    meta(
        code::ZOOM_OPERATION,
        "zoomop",
        "Power zoom",
        Control,
        Kind::Raw,
        Button,
    ),
];

pub fn lookup(code: u16) -> Option<&'static PropMeta> {
    REGISTRY.iter().find(|m| m.code == code)
}

pub fn lookup_key(key: &str) -> Option<&'static PropMeta> {
    REGISTRY.iter().find(|m| m.key == key)
}

/// How a property is changed on a camera speaking the given protocol version.
pub fn set_method(code: u16, protocol: u16) -> SetMethod {
    match lookup(code) {
        Some(m) => match m.set {
            // Cameras from 2020 on take every value directly.
            Step(_) if protocol >= PROTOCOL_V3 => Direct,
            other => other,
        },
        // Unknown property: controls live in 0xD2C0..0xD2FF, the rest are
        // ordinary settings we can try to write directly.
        None if (0xD2C0..=0xD2FF).contains(&code) => Button,
        None => Direct,
    }
}

/// f-numbers a Sony body can step through, in hundredths.
pub const F_NUMBERS: &[u16] = &[
    100, 110, 120, 140, 160, 180, 200, 220, 250, 280, 320, 350, 400, 450, 500, 560, 630, 710, 800,
    900, 1000, 1100, 1300, 1400, 1600, 1800, 2000, 2200, 2500, 2900, 3200, 3600, 4200, 4500, 5000,
    5700, 6400,
];

/// Shutter speeds a Sony body can step through, slowest first, as
/// (numerator, denominator) seconds.
pub const SHUTTER_SPEEDS: &[(u16, u16)] = &[
    (30, 1),
    (25, 1),
    (20, 1),
    (15, 1),
    (13, 1),
    (10, 1),
    (8, 1),
    (6, 1),
    (5, 1),
    (4, 1),
    (32, 10),
    (25, 10),
    (2, 1),
    (16, 10),
    (13, 10),
    (1, 1),
    (8, 10),
    (6, 10),
    (5, 10),
    (4, 10),
    (1, 3),
    (1, 4),
    (1, 5),
    (1, 6),
    (1, 8),
    (1, 10),
    (1, 13),
    (1, 15),
    (1, 20),
    (1, 25),
    (1, 30),
    (1, 40),
    (1, 50),
    (1, 60),
    (1, 80),
    (1, 100),
    (1, 125),
    (1, 160),
    (1, 200),
    (1, 250),
    (1, 320),
    (1, 400),
    (1, 500),
    (1, 640),
    (1, 800),
    (1, 1000),
    (1, 1250),
    (1, 1600),
    (1, 2000),
    (1, 2500),
    (1, 3200),
    (1, 4000),
    (1, 5000),
    (1, 6400),
    (1, 8000),
    (1, 10000),
    (1, 12500),
    (1, 16000),
    (1, 20000),
    (1, 25000),
    (1, 32000),
];

pub const SHUTTER_BULB: i64 = 0;
pub const ISO_AUTO: i64 = 0x00FF_FFFF;

/// Split a raw shutter value into (numerator, denominator).
pub fn shutter_fraction(raw: i64) -> Option<(u32, u32)> {
    let raw = raw as u32;
    let (n, d) = (raw >> 16, raw & 0xFFFF);
    if raw == 0 || raw == u32::MAX || d == 0 {
        None
    } else {
        Some((n, d))
    }
}

pub fn shutter_raw(num: u16, den: u16) -> i64 {
    ((num as i64) << 16) | den as i64
}

pub fn shutter_seconds(raw: i64) -> Option<f64> {
    shutter_fraction(raw).map(|(n, d)| n as f64 / d as f64)
}

/// Two raw shutter values that denote the same duration (30/1 and 300/10).
pub fn shutter_equal(a: i64, b: i64) -> bool {
    if a == b {
        return true;
    }
    match (shutter_fraction(a), shutter_fraction(b)) {
        (Some((an, ad)), Some((bn, bd))) => an as u64 * bd as u64 == bn as u64 * ad as u64,
        _ => false,
    }
}

/// Position of a value along the direction a positive step moves it, or None
/// when the value cannot be placed (e.g. not in the camera's list).
pub fn step_position(order: StepOrder, desc: &PropDesc, value: i64) -> Option<i64> {
    match order {
        StepOrder::EnumIndex => match &desc.form {
            Form::Enum(items) => items.iter().position(|&v| v == value).map(|p| p as i64),
            _ => None,
        },
        StepOrder::Value => match &desc.form {
            Form::Enum(items) => {
                let mut sorted = items.clone();
                sorted.sort_unstable();
                sorted.dedup();
                sorted.iter().position(|&v| v == value).map(|p| p as i64)
            }
            _ => Some(value),
        },
        StepOrder::FNumber => {
            if value <= 0 || value >= 0xFFFE {
                return None;
            }
            nearest(F_NUMBERS.iter().map(|&f| f as f64), value as f64)
        }
        StepOrder::Shutter => {
            let secs = shutter_seconds(value)?;
            // Compare on a log scale so 1/50 sits between 1/40 and 1/60.
            nearest(
                SHUTTER_SPEEDS
                    .iter()
                    .map(|&(n, d)| (n as f64 / d as f64).ln()),
                secs.ln(),
            )
        }
    }
}

fn nearest(table: impl Iterator<Item = f64>, target: f64) -> Option<i64> {
    table
        .enumerate()
        .min_by(|a, b| (a.1 - target).abs().total_cmp(&(b.1 - target).abs()))
        .map(|(i, _)| i as i64)
}

pub fn values_equal(code: u16, a: i64, b: i64) -> bool {
    if code == code::SHUTTER_SPEED {
        shutter_equal(a, b)
    } else {
        a == b
    }
}

fn trim_float(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn format_shift(value: i64, positive: char, negative: char) -> String {
    let offset = value - 192;
    if offset == 0 {
        return "0".into();
    }
    let side = if offset > 0 { positive } else { negative };
    format!("{side}{}", trim_float(offset.abs() as f64 / 4.0, 2))
}

/// Render a raw value the way the camera's own display would.
pub fn format_value(kind: Kind, value: i64) -> String {
    match kind {
        Kind::FNumber => match value {
            0 | 0xFFFE | 0xFFFF => "--".into(),
            v => format!("f/{}", trim_float(v as f64 / 100.0, 1)),
        },
        Kind::Shutter => {
            if value == SHUTTER_BULB {
                return "Bulb".into();
            }
            match shutter_fraction(value) {
                None => "--".into(),
                Some((n, 1)) => format!("{n}\""),
                Some((1, d)) => format!("1/{d}"),
                Some((n, 10)) => format!("{}\"", trim_float(n as f64 / 10.0, 1)),
                Some((n, d)) => format!("{n}/{d}"),
            }
        }
        Kind::Iso => {
            let base = value & ISO_AUTO;
            let text = if base == ISO_AUTO {
                "Auto".to_string()
            } else {
                base.to_string()
            };
            match (value >> 24) & 0xFF {
                0 => text,
                1 => format!("{text} (multi-frame NR)"),
                2 => format!("{text} (multi-frame NR: high)"),
                n => format!("{text} (mode {n})"),
            }
        }
        Kind::Ev => {
            let ev = value as f64 / 1000.0;
            // Sony encodes thirds as 300 / 700.
            if value == 0 {
                "0.0".into()
            } else {
                format!("{}{:.1}", if ev > 0.0 { "+" } else { "\u{2212}" }, ev.abs())
            }
        }
        Kind::Kelvin => {
            if value == 0 {
                "--".into()
            } else {
                format!("{value} K")
            }
        }
        Kind::Percent => {
            if value < 0 {
                "--".into()
            } else {
                format!("{value}%")
            }
        }
        Kind::ShiftAb => format_shift(value, 'A', 'B'),
        Kind::ShiftGm => format_shift(value, 'G', 'M'),
        Kind::ZoomScale => {
            if value <= 0 {
                "--".into()
            } else {
                format!("{}\u{d7}", trim_float(value as f64 / 1000.0, 1))
            }
        }
        Kind::Bytes => {
            if value <= 0 || value >= 0xFFFF_FFFF {
                "--".into()
            } else {
                format!("{} MB", trim_float(value as f64 / 1_000_000.0, 1))
            }
        }
        Kind::Seconds => {
            if !(0..0xFFFF_FFFF).contains(&value) {
                "--".into()
            } else {
                format!("{}:{:02}:{:02}", value / 3600, value / 60 % 60, value % 60)
            }
        }
        Kind::Table(table) => table
            .iter()
            .find(|(v, _)| *v == value)
            // Newer bodies put a category in the high word of some values.
            .or_else(|| table.iter().find(|(v, _)| *v == value & 0xFFFF))
            .map(|(_, name)| name.to_string())
            .unwrap_or_else(|| format!("0x{value:X}")),
        Kind::Raw => value.to_string(),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OptionView {
    pub value: i64,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RangeView {
    pub min: i64,
    pub max: i64,
    pub step: i64,
}

/// A property as the user interface sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyView {
    pub code: u16,
    pub key: String,
    pub name: String,
    pub group: Group,
    /// Current raw value; None for strings and arrays.
    pub value: Option<i64>,
    /// Current value as text.
    pub text: String,
    /// The camera accepts changes right now.
    pub enabled: bool,
    /// The property can be changed at all (it is not a status or a button).
    pub writable: bool,
    /// Changed by notching up and down rather than by writing a value.
    pub stepped: bool,
    pub options: Vec<OptionView>,
    pub range: Option<RangeView>,
}

/// Largest range we are willing to expand into a slider.
const MAX_RANGE_STEPS: i64 = 400;

pub fn describe(desc: &PropDesc, protocol: u16) -> PropertyView {
    let meta = lookup(desc.code);
    let kind = meta.map(|m| m.kind).unwrap_or(Kind::Raw);
    let method = set_method(desc.code, protocol);
    let value = desc.current.as_int();
    let text = match (&desc.current, value) {
        (_, Some(v)) => format_value(kind, v),
        (crate::codec::Value::Str(s), _) => s.clone(),
        (other, _) => format!("{other:?}"),
    };

    let opt = |v: i64| OptionView {
        value: v,
        label: format_value(kind, v),
    };

    let mut options = Vec::new();
    let mut range = None;
    match &desc.form {
        Form::Enum(items) => {
            let mut seen = std::collections::HashSet::new();
            for &v in items {
                // 0xFFFF pads the shooting-mode list on some bodies.
                let padding = desc.datatype == dt::UINT16 && v == 0xFFFF;
                if !padding && seen.insert(v) {
                    options.push(opt(v));
                }
            }
        }
        Form::Range { min, max, step } => match kind {
            // The camera reports "anything goes" for these; offer the stops
            // a Sony body actually uses.
            Kind::FNumber => options = F_NUMBERS.iter().map(|&f| opt(f as i64)).collect(),
            Kind::Shutter => {
                options = SHUTTER_SPEEDS
                    .iter()
                    .filter(|&&(n, d)| d as u32 <= 4000 * n as u32)
                    .map(|&(n, d)| opt(shutter_raw(n, d)))
                    .collect()
            }
            _ => {
                let step = (*step).max(1);
                if max > min && (max - min) / step <= MAX_RANGE_STEPS {
                    range = Some(RangeView {
                        min: *min,
                        max: *max,
                        step,
                    });
                }
            }
        },
        Form::None => {}
    }

    let writable = matches!(method, Direct | Step(_)) && value.is_some();
    PropertyView {
        code: desc.code,
        key: meta
            .map(|m| m.key.to_string())
            .unwrap_or_else(|| format!("0x{:04x}", desc.code)),
        name: meta
            .map(|m| m.name.to_string())
            .unwrap_or_else(|| format!("Property 0x{:04X}", desc.code)),
        group: meta.map(|m| m.group).unwrap_or(if method == Button {
            Group::Control
        } else {
            Group::Other
        }),
        value,
        text,
        enabled: writable && desc.enabled,
        writable,
        stepped: matches!(method, Step(_)),
        options,
        range,
    }
}

/// Turn what a person typed ("1/60", "f/8", "daylight", "800", "0x8012")
/// into a raw value for this property.
pub fn parse_value(view: &PropertyView, input: &str) -> Option<i64> {
    let wanted = input.trim().to_lowercase();
    let simplify = |label: &str| label.to_lowercase().replace('\u{2212}', "-");
    let by_label = |matches: &dyn Fn(&str) -> bool| {
        view.options
            .iter()
            .find(|o| matches(&simplify(&o.label)))
            .map(|o| o.value)
    };
    by_label(&|l| l == wanted)
        // "8" for "f/8", "30" for 30", "5500" for "5500 K", "+0.7" as typed.
        .or_else(|| {
            by_label(&|l| {
                l.trim_start_matches("f/")
                    .trim_end_matches('"')
                    .trim_end_matches(" k")
                    == wanted.trim_start_matches('+')
                    || l.trim_start_matches('+') == wanted.trim_start_matches('+')
            })
        })
        .or_else(|| match wanted.strip_prefix("0x") {
            Some(hex) => i64::from_str_radix(hex, 16).ok(),
            None => wanted.parse().ok(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_what_people_type() {
        let view = |kind: Kind, values: &[i64]| PropertyView {
            code: 0,
            key: String::new(),
            name: String::new(),
            group: Group::Other,
            value: None,
            text: String::new(),
            enabled: true,
            writable: true,
            stepped: false,
            options: values
                .iter()
                .map(|&v| OptionView {
                    value: v,
                    label: format_value(kind, v),
                })
                .collect(),
            range: None,
        };
        let shutter = view(Kind::Shutter, &[shutter_raw(30, 1), shutter_raw(1, 60)]);
        assert_eq!(parse_value(&shutter, "1/60"), Some(shutter_raw(1, 60)));
        assert_eq!(parse_value(&shutter, "30"), Some(shutter_raw(30, 1)));
        let aperture = view(Kind::FNumber, &[350, 800]);
        assert_eq!(parse_value(&aperture, "F/8"), Some(800));
        assert_eq!(parse_value(&aperture, "3.5"), Some(350));
        let ev = view(Kind::Ev, &[-700, 0, 700]);
        assert_eq!(parse_value(&ev, "-0.7"), Some(-700));
        assert_eq!(parse_value(&ev, "+0.7"), Some(700));
        let wb = view(Kind::Table(WHITE_BALANCE), &[2, 4, 0x8012]);
        assert_eq!(parse_value(&wb, "Daylight"), Some(4));
        assert_eq!(parse_value(&wb, "0x8012"), Some(0x8012));
        assert_eq!(parse_value(&wb, "nonsense"), None);
    }

    #[test]
    fn formats_exposure_values() {
        assert_eq!(format_value(Kind::FNumber, 350), "f/3.5");
        assert_eq!(format_value(Kind::FNumber, 800), "f/8");
        assert_eq!(format_value(Kind::FNumber, 1100), "f/11");
        assert_eq!(format_value(Kind::Shutter, 65586), "1/50");
        assert_eq!(format_value(Kind::Shutter, shutter_raw(300, 10)), "30\"");
        assert_eq!(format_value(Kind::Shutter, shutter_raw(25, 10)), "2.5\"");
        assert_eq!(format_value(Kind::Shutter, shutter_raw(2, 1)), "2\"");
        assert_eq!(format_value(Kind::Shutter, 0), "Bulb");
        assert_eq!(format_value(Kind::Shutter, 0xFFFF_FFFF), "--");
        assert_eq!(format_value(Kind::Iso, 16777215), "Auto");
        assert_eq!(format_value(Kind::Iso, 800), "800");
        assert_eq!(
            format_value(Kind::Iso, 16777216 + 100),
            "100 (multi-frame NR)"
        );
        assert_eq!(format_value(Kind::Ev, 0), "0.0");
        assert_eq!(format_value(Kind::Ev, 700), "+0.7");
        assert_eq!(format_value(Kind::Ev, -1300), "\u{2212}1.3");
        assert_eq!(format_value(Kind::Kelvin, 5500), "5500 K");
        assert_eq!(format_value(Kind::ShiftAb, 192), "0");
        assert_eq!(format_value(Kind::ShiftAb, 198), "A1.5");
        assert_eq!(format_value(Kind::ShiftGm, 191), "M0.25");
    }

    #[test]
    fn unknown_table_values_fall_back_to_hex() {
        assert_eq!(
            format_value(Kind::Table(WHITE_BALANCE), 0x8012),
            "Colour temperature"
        );
        assert_eq!(format_value(Kind::Table(WHITE_BALANCE), 0x9999), "0x9999");
    }

    #[test]
    fn shutter_values_compare_as_fractions() {
        assert!(shutter_equal(shutter_raw(30, 1), shutter_raw(300, 10)));
        assert!(!shutter_equal(shutter_raw(1, 50), shutter_raw(1, 60)));
        assert!(!shutter_equal(0, shutter_raw(1, 60)));
    }

    #[test]
    fn stepping_only_applies_to_the_old_protocol() {
        assert_eq!(set_method(code::ISO, 200), Step(StepOrder::EnumIndex));
        assert_eq!(set_method(code::ISO, 300), Direct);
        assert_eq!(set_method(code::WHITE_BALANCE, 200), Direct);
        assert_eq!(set_method(code::MOVIE_BUTTON, 200), Button);
        assert_eq!(set_method(0xD2FE, 200), Button);
        assert_eq!(set_method(0xD212, 200), Direct);
    }

    #[test]
    fn registry_has_no_duplicates() {
        for (i, a) in REGISTRY.iter().enumerate() {
            for b in &REGISTRY[i + 1..] {
                assert_ne!(a.code, b.code, "duplicate code 0x{:04X}", a.code);
                assert_ne!(a.key, b.key, "duplicate key {}", a.key);
            }
        }
    }
}
