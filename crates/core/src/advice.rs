//! Why a setting is locked right now, in plain words, and what to change.
//!
//! The camera only reports *that* a setting is greyed out. The reasons below
//! are the rules from Sony's help guides for the a6000-series bodies, applied
//! to what the camera reports about its mode and other settings. When no rule
//! fits we still say that the camera locked it and in which mode.

use serde::Serialize;

use crate::props::{self, code};
use crate::sony::PropDesc;

/// Who decides the exposure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    Auto,
    Program,
    Aperture,
    Shutter,
    Manual,
    Scene,
    Panorama,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Still,
    Movie,
    SlowQuick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub exposure: Exposure,
    pub media: Media,
    /// The mode as shown to the user, e.g. "Movie (P)".
    pub name: String,
}

impl Mode {
    pub fn is_movie(&self) -> bool {
        self.media != Media::Still
    }
}

/// Sort a raw shooting-mode value into who controls exposure and whether the
/// camera is set up for stills or video.
pub fn classify(program: i64) -> Mode {
    use Exposure::*;
    use Media::*;
    let name = props::lookup(code::EXPOSURE_PROGRAM)
        .map(|m| props::format_value(m.kind, program))
        .unwrap_or_default();
    // Newer bodies keep a category in the high word.
    let low = program & 0xFFFF;
    let pasm = |n: i64| {
        [Program, Aperture, Shutter, Manual]
            .get(n as usize)
            .copied()
    };
    let (exposure, media) = match low {
        1 => (Manual, Still),
        2 => (Program, Still),
        3 => (Aperture, Still),
        4 => (Shutter, Still),
        0x8000 | 0x8001 | 0x8060 => (Auto, Still),
        5..=7 | 0x8011..=0x801C | 0x8070 => (Scene, Still),
        0x8040 | 0x8041 => (Panorama, Still),
        0x8050..=0x8053 => (pasm(low - 0x8050).unwrap_or(Unknown), Movie),
        0x8054 => (Auto, Movie),
        0x8059..=0x805C => (pasm(low - 0x8059).unwrap_or(Unknown), SlowQuick),
        0x805D => (Auto, SlowQuick),
        0x8080..=0x8083 => (pasm(low - 0x8080).unwrap_or(Unknown), SlowQuick),
        0x8084..=0x8087 => (pasm(low - 0x8084).unwrap_or(Unknown), SlowQuick),
        0x8055..=0x8058 | 0x8088 | 0x808A | 0x8090..=0x8092 => (Unknown, Movie),
        _ => (Unknown, Still),
    };
    Mode {
        exposure,
        media,
        name,
    }
}

/// Read-only view of what the camera last reported.
#[derive(Clone, Copy)]
pub struct Facts<'a>(pub &'a [PropDesc]);

impl Facts<'_> {
    pub fn get(&self, code: u16) -> Option<i64> {
        self.0
            .iter()
            .find(|p| p.code == code)
            .and_then(PropDesc::int)
    }

    pub fn has(&self, code: u16) -> bool {
        self.0.iter().any(|p| p.code == code)
    }

    pub fn mode(&self) -> Option<Mode> {
        self.get(code::EXPOSURE_PROGRAM).map(classify)
    }

    fn is(&self, code: u16, value: i64) -> bool {
        self.get(code) == Some(value)
    }

    fn raw_only(&self) -> bool {
        self.is(code::COMPRESSION, 0x10) || self.is(code::FILE_FORMAT, 0x01)
    }

    fn raw_involved(&self) -> bool {
        matches!(self.get(code::COMPRESSION), Some(0x10..=0x14))
            || matches!(self.get(code::FILE_FORMAT), Some(1 | 2 | 4))
    }

    fn picture_effect_on(&self) -> bool {
        self.get(code::PICTURE_EFFECT).is_some_and(|v| v != 0x8000)
    }

    fn picture_profile_on(&self) -> bool {
        self.get(code::PICTURE_PROFILE).is_some_and(|v| v != 0)
    }

    fn iso_auto(&self) -> bool {
        self.get(code::ISO)
            .is_some_and(|v| v & 0x00FF_FFFF == 0x00FF_FFFF)
    }
}

const WB_COLOR_TEMP: i64 = 0x8012;
const FOCUS_MANUAL: i64 = 0x0001;

fn how_to_switch(mode: &Mode, wanted: &str) -> String {
    if mode.is_movie() {
        format!("On the camera, set MENU \u{203a} Exposure Mode to {wanted}.")
    } else {
        format!("Turn the camera's mode dial to {wanted}.")
    }
}

/// Why the camera will not take a change to this setting right now. Call it
/// only for settings the camera reports as locked.
pub fn why_locked(code: u16, facts: Facts<'_>) -> String {
    use Exposure::*;
    let mode = facts.mode().unwrap_or(Mode {
        exposure: Unknown,
        media: Media::Still,
        name: String::new(),
    });
    let name = props::lookup(code)
        .map(|m| m.name)
        .unwrap_or("This setting");
    let in_mode = if mode.name.is_empty() {
        "in the current mode".to_string()
    } else {
        format!("in {}", mode.name)
    };
    let automatic = matches!(mode.exposure, Auto | Scene | Panorama);
    let leave_auto = || {
        if mode.is_movie() {
            "On the camera, set MENU \u{203a} Exposure Mode to P, A, S or M.".to_string()
        } else {
            "Turn the camera's mode dial to P, A, S or M.".to_string()
        }
    };

    let reason = match code {
        code::SHUTTER_SPEED if matches!(mode.exposure, Program | Aperture) || automatic => {
            Some(format!(
                "The camera picks the shutter speed {in_mode}. {}",
                how_to_switch(&mode, "S or M")
            ))
        }
        code::F_NUMBER if matches!(mode.exposure, Program | Shutter) || automatic => Some(format!(
            "The camera picks the aperture {in_mode}. {}",
            how_to_switch(&mode, "A or M")
        )),
        code::F_NUMBER if matches!(facts.get(code), Some(0 | 0xFFFE | 0xFFFF) | None) => Some(
            "This lens has no electronic aperture, so the aperture is set on the lens itself."
                .into(),
        ),
        code::ISO if automatic => Some(format!("ISO is automatic {in_mode}. {}", leave_auto())),
        code::EXPOSURE_COMP if automatic => Some(format!(
            "Exposure compensation is not available {in_mode}. {}",
            leave_auto()
        )),
        code::EXPOSURE_COMP if mode.exposure == Manual && !facts.iso_auto() => Some(
            "In M with a fixed ISO there is nothing to compensate. Set ISO to Auto to use \
             exposure compensation in M."
                .into(),
        ),
        code::COLOR_TEMP if !facts.is(code::WHITE_BALANCE, WB_COLOR_TEMP) && !automatic => {
            Some("Set White balance to Colour temperature to dial in a Kelvin value.".into())
        }
        code::WHITE_BALANCE | code::COLOR_TEMP | code::WB_SHIFT_AB | code::WB_SHIFT_GM
            if automatic =>
        {
            Some(format!(
                "White balance is automatic {in_mode}. {}",
                leave_auto()
            ))
        }
        code::DRO | code::CREATIVE_STYLE if facts.picture_profile_on() => Some(format!(
            "{name} is switched off while a Picture profile is active."
        )),
        code::DRO | code::CREATIVE_STYLE if facts.picture_effect_on() => Some(format!(
            "{name} is switched off while a Picture effect is on. Set Picture effect to Off."
        )),
        code::PICTURE_EFFECT if facts.raw_involved() && !mode.is_movie() => Some(
            "Picture effects need Still quality set to JPEG. They are not available with RAW."
                .into(),
        ),
        code::PICTURE_EFFECT if facts.picture_profile_on() => {
            Some("Picture effects are not available while a Picture profile is active.".into())
        }
        code::DRO | code::CREATIVE_STYLE | code::PICTURE_EFFECT | code::METERING if automatic => {
            Some(format!(
                "The camera chooses {} itself {in_mode}. {}",
                name.to_lowercase(),
                leave_auto()
            ))
        }
        code::FOCUS_AREA | code::AF_TRACKING_SENSITIVITY
            if facts.is(code::FOCUS_MODE, FOCUS_MANUAL) =>
        {
            Some(format!(
                "{name} does not apply in manual focus. Set Focus mode to an autofocus mode."
            ))
        }
        code::FOCUS_AREA if automatic => Some(format!(
            "The camera chooses the focus area itself {in_mode}. {}",
            leave_auto()
        )),
        code::FOCUS_MODE => Some(
            "The camera will not change focus mode right now. If the lens has an AF/MF switch, \
             set it to AF."
                .into(),
        ),
        code::FOCUS_NEAR_FAR => Some(
            "Stepping focus by hand needs manual focus. Set Focus mode to MF (and the lens \
             switch to AF, so the camera can drive the lens)."
                .into(),
        ),
        code::FLASH_MODE | code::FLASH_COMP | code::RED_EYE | code::WIRELESS_FLASH
            if mode.is_movie() =>
        {
            Some("The flash is not used in movie mode.".into())
        }
        code::FLASH_MODE | code::FLASH_COMP | code::RED_EYE | code::WIRELESS_FLASH => {
            Some("Raise the pop-up flash or attach a flash to change flash settings.".into())
        }
        code::IMAGE_SIZE if facts.raw_only() => {
            Some("Still size is fixed while Still quality is RAW.".into())
        }
        code::ZOOM_SETTING if facts.raw_involved() => {
            Some("Clear Image Zoom and Digital zoom need Still quality set to JPEG.".into())
        }
        code::DRIVE_MODE
        | code::COMPRESSION
        | code::IMAGE_SIZE
        | code::ASPECT_RATIO
        | code::FILE_FORMAT
        | code::JPEG_QUALITY
        | code::SAVE_DESTINATION
        | code::INTERVAL_REC
            if mode.is_movie() =>
        {
            Some(format!(
                "{name} is a stills setting and is locked {in_mode}. Turn the mode dial to a \
                 stills mode to change it."
            ))
        }
        code::MOVIE_FORMAT | code::MOVIE_SETTING if facts.is(code::MOVIE_STATE, 1) => {
            Some("Stop recording to change the movie format.".into())
        }
        _ => None,
    };
    reason.unwrap_or_else(|| format!("The camera has {} locked {in_mode}.", name.to_lowercase()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Tip,
    Warning,
}

/// Something about the camera's state worth telling the user unprompted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// Stable name, so a notice can be dismissed for good.
    pub id: &'static str,
    pub level: Level,
    pub text: String,
}

pub fn notices(facts: Facts<'_>) -> Vec<Notice> {
    let mut out = Vec::new();
    let mut add = |id, level, text: String| out.push(Notice { id, level, text });

    if let Some(v) = facts.get(code::OVERHEAT).filter(|&v| v > 0) {
        add(
            "overheat",
            Level::Warning,
            if v >= 2 {
                "The camera reports it is overheating and may shut down.".into()
            } else {
                "The camera reports it is getting hot.".into()
            },
        );
    }
    if let Some(level) = facts
        .get(code::BATTERY_LEVEL)
        .filter(|l| (0..=15).contains(l))
    {
        add(
            "battery",
            Level::Warning,
            format!("Battery is at {level}%."),
        );
    }
    if let Some(mode) = facts.mode() {
        match (mode.exposure, mode.media) {
            (Exposure::Auto | Exposure::Scene, _) => add(
                "auto-mode",
                Level::Tip,
                format!(
                    "The camera is in {}, so it chooses exposure and colour itself and most \
                     settings here are locked. For full control turn the mode dial to Movie \
                     and set Exposure Mode to M.",
                    mode.name
                ),
            ),
            (Exposure::Panorama, _) => add(
                "panorama",
                Level::Tip,
                "The mode dial is on Sweep Panorama, which locks most settings. Turn it to \
                 Movie for webcam use."
                    .into(),
            ),
            (_, Media::Still) => add(
                "stills-mode",
                Level::Tip,
                format!(
                    "The mode dial is on a stills mode ({}). The HDMI picture then shows the \
                     stills preview. Turn the dial to Movie so framing and exposure match video.",
                    mode.name
                ),
            ),
            (_, Media::SlowQuick) => add(
                "sq-mode",
                Level::Tip,
                "The mode dial is on S&Q (slow and quick motion). Turn it to Movie for normal \
                 video."
                    .into(),
            ),
            _ => {}
        }
    }
    if facts.is(code::MOVIE_STATE, 2) {
        add(
            "cannot-record",
            Level::Tip,
            "The camera cannot record right now. Recording needs a memory card with free space; \
             the HDMI output for the Cam Link works without one."
                .into(),
        );
    }
    out
}

/// What stands between the user and zooming over USB. None when zoom works.
pub fn usb_zoom_problem(has_zoom_control: bool, facts: Facts<'_>) -> Option<String> {
    if !has_zoom_control {
        return Some(
            "This camera has no zoom command in its USB remote mode (bodies from about 2020 on \
             do)."
                .into(),
        );
    }
    if facts.is(code::ZOOM_ENABLED, 0) {
        return Some(if facts.is(code::ZOOM_SETTING, 1) {
            "Zoom needs a power zoom lens. With other lenses, set Zoom range to Clear Image \
             Zoom or Digital zoom."
                .into()
        } else {
            "The camera cannot zoom right now. Clear Image Zoom and Digital zoom need Still \
             quality set to JPEG."
                .into()
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{dt, Value};
    use crate::sony::Form;

    fn prop(code: u16, value: i64) -> PropDesc {
        PropDesc {
            code,
            datatype: dt::UINT32,
            get_set: 1,
            is_enabled: 0,
            enabled: false,
            default: Value::Int(0),
            current: Value::Int(value),
            form: Form::None,
        }
    }

    #[test]
    fn modes_are_sorted_by_who_sets_exposure() {
        assert_eq!(classify(1).exposure, Exposure::Manual);
        assert_eq!(classify(0x8000).exposure, Exposure::Auto);
        let movie_p = classify(0x8050);
        assert_eq!(
            (movie_p.exposure, movie_p.media),
            (Exposure::Program, Media::Movie)
        );
        assert_eq!(movie_p.name, "Movie (P)");
        assert_eq!(classify(0x8053).exposure, Exposure::Manual);
        assert_eq!(classify(0x805A).media, Media::SlowQuick);
        // Newer bodies add a category in the high word.
        assert_eq!(classify(0x0007_8053).exposure, Exposure::Manual);
        assert_eq!(classify(0x0001_0002).exposure, Exposure::Program);
    }

    #[test]
    fn shutter_advice_names_the_mode_and_the_fix() {
        let props = [prop(code::EXPOSURE_PROGRAM, 0x8050)];
        let why = why_locked(code::SHUTTER_SPEED, Facts(&props));
        assert!(why.contains("Movie (P)"), "{why}");
        assert!(why.contains("Exposure Mode to S or M"), "{why}");

        let props = [prop(code::EXPOSURE_PROGRAM, 3)];
        let why = why_locked(code::SHUTTER_SPEED, Facts(&props));
        assert!(why.contains("mode dial to S or M"), "{why}");
    }

    #[test]
    fn colour_temperature_points_at_white_balance() {
        let props = [
            prop(code::EXPOSURE_PROGRAM, 0x8053),
            prop(code::WHITE_BALANCE, 2),
        ];
        let why = why_locked(code::COLOR_TEMP, Facts(&props));
        assert!(why.contains("Colour temperature"), "{why}");
    }

    #[test]
    fn exposure_compensation_in_manual_needs_auto_iso() {
        let props = [prop(code::EXPOSURE_PROGRAM, 1), prop(code::ISO, 800)];
        assert!(why_locked(code::EXPOSURE_COMP, Facts(&props)).contains("ISO to Auto"));
    }

    #[test]
    fn unknown_reasons_still_say_something() {
        let props = [prop(code::EXPOSURE_PROGRAM, 1)];
        let why = why_locked(code::SAVE_DESTINATION, Facts(&props));
        assert_eq!(why, "The camera has save stills to locked in M.");
    }

    #[test]
    fn notices_cover_auto_and_stills_modes() {
        let auto = [prop(code::EXPOSURE_PROGRAM, 0x8000)];
        assert_eq!(notices(Facts(&auto))[0].id, "auto-mode");
        let stills = [prop(code::EXPOSURE_PROGRAM, 1)];
        assert_eq!(notices(Facts(&stills))[0].id, "stills-mode");
        let movie = [
            prop(code::EXPOSURE_PROGRAM, 0x8053),
            prop(code::BATTERY_LEVEL, 100),
        ];
        assert!(notices(Facts(&movie)).is_empty());
    }

    #[test]
    fn zoom_over_usb_explains_what_is_missing() {
        assert!(usb_zoom_problem(false, Facts(&[]))
            .unwrap()
            .contains("no zoom command"));
        let off = [prop(code::ZOOM_ENABLED, 0), prop(code::ZOOM_SETTING, 1)];
        assert!(usb_zoom_problem(true, Facts(&off))
            .unwrap()
            .contains("power zoom lens"));
        let on = [prop(code::ZOOM_ENABLED, 1)];
        assert_eq!(usb_zoom_problem(true, Facts(&on)), None);
    }
}
