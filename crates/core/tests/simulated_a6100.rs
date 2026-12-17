//! End-to-end checks of the control path against the simulated a6100.

use alphacontrol_core::codec::dt;
use alphacontrol_core::props::{self, ISO_AUTO, code, shutter_raw};
use alphacontrol_core::sim::{SimCamera, SimHandle};
use alphacontrol_core::sony::{PROTOCOL_V2, SonyCamera, Timing, op};
use alphacontrol_core::{Error, describe};

fn connect() -> (SonyCamera, SimHandle) {
    let (sim, handle) = SimCamera::a6100();
    let mut camera = SonyCamera::connect(Box::new(sim)).expect("handshake succeeds");
    camera.timing = Timing::instant();
    (camera, handle)
}

fn view(camera: &SonyCamera, code: u16) -> alphacontrol_core::PropertyView {
    describe(
        camera.prop(code).expect("property exists"),
        camera.protocol(),
    )
}

#[test]
fn handshake_follows_sonys_sequence() {
    let (camera, sim) = connect();
    assert_eq!(camera.info().model, "ILCE-6100");
    assert_eq!(camera.protocol(), PROTOCOL_V2);

    let ops: Vec<(u16, Vec<u32>)> = sim
        .log()
        .into_iter()
        .map(|l| (l.opcode, l.params))
        .collect();
    assert_eq!(
        ops,
        vec![
            (0x1001, vec![]),
            (op::SDIO_CONNECT, vec![1, 0, 0]),
            (op::SDIO_CONNECT, vec![2, 0, 0]),
            (op::SDIO_GET_EXT_DEVICE_INFO, vec![300, 1]),
            (op::SDIO_CONNECT, vec![3, 0, 0]),
            (op::GET_ALL_PROPS, vec![]),
        ]
    );
}

#[test]
fn every_property_of_the_real_listing_is_parsed() {
    let (camera, _) = connect();
    // 36 settings and status values plus 16 controls.
    assert_eq!(camera.props().len(), 52);

    let iso = view(&camera, code::ISO);
    assert_eq!(iso.text, "Auto");
    assert!(iso.stepped && iso.enabled);
    assert_eq!(iso.options[5].label, "100");

    let shutter = view(&camera, code::SHUTTER_SPEED);
    assert_eq!(shutter.text, "1/50");
    assert_eq!(shutter.options.first().unwrap().label, "30\"");
    assert_eq!(shutter.options.last().unwrap().label, "1/4000");

    assert_eq!(view(&camera, code::F_NUMBER).text, "f/3.5");
    assert_eq!(view(&camera, code::WHITE_BALANCE).text, "Auto");
    assert_eq!(view(&camera, code::EXPOSURE_PROGRAM).text, "Movie (M)");
    assert_eq!(view(&camera, code::BATTERY_LEVEL).text, "87%");

    // Padding entries in the shooting-mode list are dropped.
    assert!(
        view(&camera, code::EXPOSURE_PROGRAM)
            .options
            .iter()
            .all(|o| o.value != 0xFFFF)
    );
}

#[test]
fn colour_temperature_unlocks_with_white_balance() {
    let (mut camera, _) = connect();
    let kelvin = view(&camera, code::COLOR_TEMP);
    assert!(
        !kelvin.enabled,
        "greyed out while white balance is automatic"
    );
    assert_eq!(kelvin.text, "--");
    assert!(matches!(
        camera.set(code::COLOR_TEMP, 4300),
        Err(Error::Unsupported(_))
    ));

    assert!(camera.set(code::WHITE_BALANCE, 0x8012).unwrap().reached);
    let kelvin = view(&camera, code::COLOR_TEMP);
    assert!(kelvin.enabled);
    assert_eq!(
        kelvin.range.as_ref().map(|r| (r.min, r.max, r.step)),
        Some((2500, 9900, 100))
    );

    assert!(camera.set(code::COLOR_TEMP, 4300).unwrap().reached);
    assert_eq!(view(&camera, code::COLOR_TEMP).text, "4300 K");
}

#[test]
fn direct_settings_use_set_value() {
    let (mut camera, sim) = connect();
    sim.clear_log();
    assert!(camera.set(code::DRO, 0x13).unwrap().reached);
    assert_eq!(view(&camera, code::DRO).text, "DRO Lv3");
    let writes: Vec<_> = sim
        .log()
        .into_iter()
        .filter(|l| l.opcode != op::GET_ALL_PROPS)
        .collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].opcode, op::SET_VALUE);
    assert_eq!(writes[0].params, vec![code::DRO as u32]);
    assert_eq!(writes[0].data_out, vec![0x13]);
}

#[test]
fn focus_mode_is_settable_although_reported_display_only() {
    let (mut camera, _) = connect();
    assert!(view(&camera, code::FOCUS_MODE).enabled);
    assert!(camera.set(code::FOCUS_MODE, 1).unwrap().reached);
    assert_eq!(view(&camera, code::FOCUS_MODE).text, "MF");
}

#[test]
fn shutter_speed_is_notched_never_written() {
    let (mut camera, sim) = connect();
    sim.clear_log();
    let outcome = camera
        .set(code::SHUTTER_SPEED, shutter_raw(1, 100))
        .unwrap();
    assert!(outcome.reached);
    assert_eq!(view(&camera, code::SHUTTER_SPEED).text, "1/100");

    let log = sim.log();
    assert!(log.iter().all(|l| l.opcode != op::SET_VALUE));
    let notches: Vec<i8> = log
        .iter()
        .filter(|l| l.opcode == op::CONTROL)
        .map(|l| l.data_out[0] as i8)
        .collect();
    // 1/50 -> 1/60 -> 1/80 -> 1/100 in a single jump of three.
    assert_eq!(notches, vec![3]);

    // And back down to a slow speed, written by the camera as 25/10.
    assert!(
        camera
            .set(code::SHUTTER_SPEED, shutter_raw(25, 10))
            .unwrap()
            .reached
    );
    assert_eq!(view(&camera, code::SHUTTER_SPEED).text, "2.5\"");
}

#[test]
fn iso_recovers_when_the_camera_lists_values_it_cannot_select() {
    let (mut camera, sim) = connect();
    // The list holds ISO 25 to 80, which movie mode skips, so the first jump
    // from Auto overshoots and single notches bring it back.
    let outcome = camera.set(code::ISO, 800).unwrap();
    assert!(outcome.reached, "ended on {}", outcome.value);
    assert_eq!(sim.value(code::ISO), Some(800));

    let outcome = camera.set(code::ISO, ISO_AUTO).unwrap();
    assert!(outcome.reached);
}

#[test]
fn unreachable_values_stop_cleanly() {
    let (mut camera, sim) = connect();
    // ISO 50 is listed but not selectable: we end on the nearest stop.
    let outcome = camera.set(code::ISO, 50).unwrap();
    assert!(!outcome.reached);
    assert_eq!(outcome.value, sim.value(code::ISO).unwrap());

    // The kit lens stops at f/22.
    let outcome = camera.set(code::F_NUMBER, 3200).unwrap();
    assert!(!outcome.reached);
    assert_eq!(outcome.value, 2200);

    // Movie mode limits exposure compensation to 2 EV.
    let outcome = camera.set(code::EXPOSURE_COMP, 3000).unwrap();
    assert!(!outcome.reached);
    assert_eq!(outcome.value, 2000);

    // A value the camera does not list at all is refused up front.
    assert!(camera.set(code::ISO, 123).is_err());
}

#[test]
fn aperture_and_exposure_compensation_reach_their_targets() {
    let (mut camera, _) = connect();
    assert!(camera.set(code::F_NUMBER, 800).unwrap().reached);
    assert_eq!(view(&camera, code::F_NUMBER).text, "f/8");
    assert!(camera.set(code::F_NUMBER, 400).unwrap().reached);

    assert!(camera.set(code::EXPOSURE_COMP, -1300).unwrap().reached);
    assert_eq!(view(&camera, code::EXPOSURE_COMP).text, "\u{2212}1.3");
    assert!(camera.set(code::EXPOSURE_COMP, 700).unwrap().reached);
    assert!(camera.set(code::EXPOSURE_COMP, 0).unwrap().reached);
}

#[test]
fn nudging_moves_one_notch() {
    let (mut camera, _) = connect();
    let up = camera.nudge(code::SHUTTER_SPEED, 1).unwrap();
    assert_eq!(props::format_value(props::Kind::Shutter, up.value), "1/60");
    let down = camera.nudge(code::SHUTTER_SPEED, -2).unwrap();
    assert_eq!(
        props::format_value(props::Kind::Shutter, down.value),
        "1/40"
    );

    // At the end of the range nothing moves and we say so.
    camera.set(code::F_NUMBER, 350).unwrap();
    assert!(!camera.nudge(code::F_NUMBER, -1).unwrap().reached);
}

#[test]
fn settings_changed_on_the_camera_show_up_on_refresh() {
    let (mut camera, sim) = connect();
    sim.turn_dial(code::ISO, 3200);
    camera.refresh().unwrap();
    assert_eq!(view(&camera, code::ISO).text, "3200");
}

#[test]
fn movie_button_toggles_recording() {
    let (mut camera, sim) = connect();
    sim.clear_log();
    assert!(camera.toggle_movie().unwrap());
    assert_eq!(view(&camera, code::MOVIE_STATE).text, "Recording");
    assert!(!camera.toggle_movie().unwrap());

    let presses: Vec<_> = sim
        .log()
        .into_iter()
        .filter(|l| l.opcode == op::CONTROL)
        .map(|l| (l.params[0] as u16, l.data_out))
        .collect();
    // Down is 2, up is 1, as 16-bit values.
    assert_eq!(
        presses,
        vec![
            (code::MOVIE_BUTTON, vec![2, 0]),
            (code::MOVIE_BUTTON, vec![1, 0]),
            (code::MOVIE_BUTTON, vec![2, 0]),
            (code::MOVIE_BUTTON, vec![1, 0]),
        ]
    );
}

#[test]
fn stills_go_to_the_card_or_to_the_computer() {
    let (mut camera, sim) = connect();
    let dir = std::env::temp_dir().join(format!("alphacontrol-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    // Card only: nothing to download.
    assert!(camera.capture_still(&dir).unwrap().is_empty());
    assert_eq!(sim.stills_taken(), 1);

    // Computer + card: the picture is fetched and saved.
    camera.set(code::SAVE_DESTINATION, 0x11).unwrap();
    let saved = camera.capture_still(&dir).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].file_name().unwrap(), "DSC00002.JPG");
    assert!(std::fs::read(&saved[0]).unwrap().starts_with(&[0xFF, 0xD8]));
    assert_eq!(sim.value(code::OBJECT_IN_MEMORY), Some(0));

    // The shutter is released again afterwards.
    assert_eq!(sim.value(code::SHUTTER_FULL), Some(1));
    assert_eq!(sim.value(code::SHUTTER_HALF), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_view_is_never_requested() {
    let (mut camera, sim) = connect();
    let dir = std::env::temp_dir().join(format!("alphacontrol-lv-{}", std::process::id()));
    camera.set(code::SAVE_DESTINATION, 0x11).unwrap();
    camera.set(code::ISO, 400).unwrap();
    camera.set(code::WHITE_BALANCE, 4).unwrap();
    camera.toggle_movie().unwrap();
    camera.toggle_movie().unwrap();
    camera.capture_still(&dir).unwrap();
    camera.set(code::FOCUS_MODE, 1).unwrap();
    camera.focus_nudge(3).unwrap();
    for _ in 0..5 {
        camera.refresh().unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);

    const LIVE_VIEW_HANDLE: u32 = 0xFFFF_C002;
    for entry in sim.log() {
        assert!(
            !entry.params.contains(&LIVE_VIEW_HANDLE),
            "operation 0x{:04X} asked for the live view object",
            entry.opcode
        );
        // The only objects ever fetched are captured stills.
        if matches!(entry.opcode, 0x1008 | 0x1009) {
            assert_eq!(entry.params, vec![0xFFFF_C001]);
        }
    }
}

#[test]
fn read_only_and_button_properties_refuse_values() {
    let (mut camera, _) = connect();
    assert!(matches!(
        camera.set(code::BATTERY_LEVEL, 50),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        camera.set(code::MOVIE_BUTTON, 2),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(camera.set(0xD999, 1), Err(Error::Unsupported(_))));
    // Raw protocol errors carry the camera's answer.
    let err = camera.set_direct(code::ISO, dt::UINT32, 800).unwrap_err();
    assert!(err.to_string().contains("access denied"), "{err}");
}

#[test]
fn the_mode_dial_locks_settings_and_the_advice_says_why() {
    use alphacontrol_core::advice::{Facts, why_locked};
    let (mut camera, sim) = connect();
    assert!(view(&camera, code::SHUTTER_SPEED).enabled);

    // Somebody turns the dial on the camera to Movie (P).
    sim.turn_dial(code::EXPOSURE_PROGRAM, 0x8050);
    camera.refresh().unwrap();
    assert!(!view(&camera, code::SHUTTER_SPEED).enabled);
    assert!(!view(&camera, code::F_NUMBER).enabled);
    assert!(view(&camera, code::ISO).enabled);
    let why = why_locked(code::SHUTTER_SPEED, Facts(camera.props()));
    assert!(why.contains("Movie (P)") && why.contains("S or M"), "{why}");

    // Intelligent Auto takes everything over.
    sim.turn_dial(code::EXPOSURE_PROGRAM, 0x8000);
    camera.refresh().unwrap();
    assert!(!view(&camera, code::ISO).enabled);
    assert!(!view(&camera, code::WHITE_BALANCE).enabled);
    assert!(camera.set(code::WHITE_BALANCE, 4).is_err());
    assert_eq!(sim.value(code::WHITE_BALANCE), Some(2));
}

#[test]
fn manual_focus_steps_need_manual_focus() {
    use alphacontrol_core::advice::{Facts, why_locked};
    let (mut camera, _sim) = connect();
    assert!(camera.focus_nudge(1).is_err());
    assert!(why_locked(code::FOCUS_NEAR_FAR, Facts(camera.props())).contains("MF"));
    camera.set(code::FOCUS_MODE, 1).unwrap();
    camera.focus_nudge(1).unwrap();
}

#[test]
fn the_a6100_has_no_zoom_over_usb() {
    use alphacontrol_core::advice::{Facts, usb_zoom_problem};
    let (mut camera, _sim) = connect();
    assert!(!camera.has_control(code::ZOOM_OPERATION));
    assert!(matches!(camera.zoom(1), Err(Error::Unsupported(_))));
    assert!(usb_zoom_problem(false, Facts(camera.props())).is_some());
}

#[test]
fn newer_bodies_zoom_over_usb() {
    let (sim, handle) = SimCamera::with_usb_zoom();
    let mut camera = SonyCamera::connect(Box::new(sim)).unwrap();
    camera.timing = Timing::instant();
    assert!(camera.has_control(code::ZOOM_OPERATION));

    camera.zoom(1).unwrap();
    camera.refresh().unwrap();
    camera.refresh().unwrap();
    assert_eq!(handle.value(code::ZOOM_SCALE), Some(1200));
    camera.zoom(0).unwrap();
    camera.refresh().unwrap();
    assert_eq!(handle.value(code::ZOOM_SCALE), Some(1200));
    assert_eq!(view(&camera, code::ZOOM_SCALE).text, "1.2\u{d7}");

    // One byte, signed: +1 tele, 0 stop.
    let sent: Vec<Vec<u8>> = handle
        .log()
        .into_iter()
        .filter(|o| o.opcode == op::CONTROL && o.params == [code::ZOOM_OPERATION as u32])
        .map(|o| o.data_out)
        .collect();
    assert_eq!(sent, [vec![1], vec![0]]);
}
