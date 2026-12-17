//! `alphactl`: drive the camera from a terminal. Mostly a diagnostic tool:
//! `alphactl dump` produces what a bug report needs.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use alphacontrol_core::ble::{self, Button, Jog};
use alphacontrol_core::props::{self, Group, PropertyView};
use alphacontrol_core::{advice, describe, Error, Result, SonyCamera, DEMO_ID};

const USAGE: &str = "\
alphactl - control a Sony Alpha camera in PC Remote mode, without live view

USAGE: alphactl [--demo] <command>

  list                 cameras that are plugged in
  doctor               what the computer sees on USB, for when no camera is found
  status               every setting and its current value
  get <setting>        one setting with the values it accepts
  set <setting> <val>  change a setting, e.g. `set iso 800`, `set shutter 1/60`
  step <setting> <n>   notch a setting up or down, e.g. `step fnumber -1`
  rec                  start or stop movie recording
  capture [folder]     take a still (saved to the folder if the camera hands it over)
  focus <n>            nudge manual focus, -7 (near) to 7 (far)
  zoom <in|out> [ms]   zoom over USB (only bodies that offer it; not the a6100)
  watch                print settings as they change, until Ctrl+C
  dump                 raw camera data for bug reports
  experiment hdmi [s]  guided test: does HDMI depend on live view requests?

  bt scan              Sony cameras advertising over Bluetooth
  bt <address> <action> [ms]
                       act as the camera's Bluetooth remote; actions are
                       zoom-in, zoom-out, focus-near, focus-far (held for ms,
                       default 500), rec, shoot, c1, afon

  --demo               use the built-in simulated a6100 instead of a camera

Settings are named by key (iso, shutter, fnumber, expcomp, wb, colortemp,
focusmode, ...); `status` lists them all.";

fn connect(demo: bool) -> Result<SonyCamera> {
    if demo {
        alphacontrol_core::open(DEMO_ID)
    } else {
        alphacontrol_core::open_first()
    }
}

fn views(camera: &SonyCamera) -> Vec<PropertyView> {
    camera
        .props()
        .iter()
        .map(|p| describe(p, camera.protocol()))
        .collect()
}

fn find(camera: &SonyCamera, name: &str) -> Result<PropertyView> {
    let name = name.to_lowercase();
    let hex = name
        .strip_prefix("0x")
        .and_then(|h| u16::from_str_radix(h, 16).ok());
    views(camera)
        .into_iter()
        .find(|v| v.key == name || Some(v.code) == hex)
        .ok_or_else(|| {
            Error::Unsupported(format!(
                "no setting called \"{name}\"; see `alphactl status`"
            ))
        })
}

fn print_status(camera: &SonyCamera) {
    let info = camera.info();
    println!(
        "{} {} (firmware {}), Sony protocol {}.{:02}, {}",
        info.manufacturer,
        info.model,
        info.device_version,
        camera.protocol() / 100,
        camera.protocol() % 100,
        camera.link()
    );
    let all = views(camera);
    for (group, title) in [
        (Group::Exposure, "Exposure"),
        (Group::Color, "Colour"),
        (Group::Focus, "Focus"),
        (Group::Zoom, "Zoom"),
        (Group::Image, "Stills"),
        (Group::Status, "Status"),
        (Group::Other, "Other"),
    ] {
        let members: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        if members.is_empty() {
            continue;
        }
        println!("\n{title}");
        for v in members {
            let state = match (v.writable, v.enabled) {
                (true, true) => "",
                (true, false) => "  (locked by camera mode)",
                _ => "  (read only)",
            };
            println!("  {:<14} {:<32} {}{}", v.key, v.name, v.text, state);
        }
    }
}

fn run(args: &[String], demo: bool) -> Result<()> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    let need = |i: usize, what: &str| {
        arg(i).ok_or_else(|| Error::Unsupported(format!("missing {what}\n\n{USAGE}")))
    };
    match arg(0) {
        Some("list") => {
            let cameras = alphacontrol_core::list();
            if cameras.is_empty() {
                println!("No Sony camera found.\n\n{}", alphacontrol_core::diagnose());
            }
            for c in cameras {
                println!("{}\n    {}", c.name, c.id);
            }
        }
        Some("doctor") => print!("{}", alphacontrol_core::diagnose()),
        Some("status") => print_status(&connect(demo)?),
        Some("get") => {
            let camera = connect(demo)?;
            let v = find(&camera, need(1, "a setting name")?)?;
            println!("{} = {}", v.name, v.text);
            if let Some(r) = &v.range {
                println!("  range {} to {} in steps of {}", r.min, r.max, r.step);
            }
            if !v.options.is_empty() {
                let labels: Vec<_> = v.options.iter().map(|o| o.label.as_str()).collect();
                println!("  accepts: {}", labels.join(", "));
            }
        }
        Some("set") => {
            let mut camera = connect(demo)?;
            let v = find(&camera, need(1, "a setting name")?)?;
            let input = need(2, "a value")?;
            let target = props::parse_value(&v, input).ok_or_else(|| {
                Error::Unsupported(format!("\"{input}\" is not a value {} accepts", v.name))
            })?;
            let outcome = camera.set(v.code, target)?;
            let now = find(&camera, &v.key)?;
            if outcome.reached {
                println!("{} = {}", now.name, now.text);
            } else {
                println!(
                    "{} stopped at {} (the camera would not go to {input})",
                    now.name, now.text
                );
            }
        }
        Some("step") => {
            let mut camera = connect(demo)?;
            let v = find(&camera, need(1, "a setting name")?)?;
            let n: i8 = need(2, "a number of notches")?.parse().map_err(|_| {
                Error::Unsupported("notches must be a whole number like 1 or -2".into())
            })?;
            camera.nudge(v.code, n)?;
            let now = find(&camera, &v.key)?;
            println!("{} = {}", now.name, now.text);
        }
        Some("rec") => {
            let mut camera = connect(demo)?;
            let recording = camera.toggle_movie()?;
            println!(
                "{}",
                if recording {
                    "Recording."
                } else {
                    "Recording stopped."
                }
            );
        }
        Some("capture") => {
            let mut camera = connect(demo)?;
            let dir = PathBuf::from(arg(1).unwrap_or("."));
            let saved = camera.capture_still(&dir)?;
            if saved.is_empty() {
                println!("Shutter released. The picture is on the camera's card.");
            }
            for path in saved {
                println!("Saved {}", path.display());
            }
        }
        Some("focus") => {
            let mut camera = connect(demo)?;
            let n: i8 = need(1, "an amount from -7 to 7")?.parse().map_err(|_| {
                Error::Unsupported("the amount must be a whole number from -7 to 7".into())
            })?;
            camera.focus_nudge(n)?;
        }
        Some("zoom") => {
            let mut camera = connect(demo)?;
            let direction = match need(1, "a direction: in or out")? {
                "in" | "tele" => 1,
                "out" | "wide" => -1,
                other => {
                    return Err(Error::Unsupported(format!(
                        "\"{other}\" is not a zoom direction; use in or out"
                    )))
                }
            };
            let hold = millis(arg(2))?;
            if let Some(problem) = advice::usb_zoom_problem(
                camera.has_control(props::code::ZOOM_OPERATION),
                advice::Facts(camera.props()),
            ) {
                return Err(Error::Unsupported(problem));
            }
            camera.zoom(direction)?;
            std::thread::sleep(hold);
            camera.zoom(0)?;
        }
        Some("experiment") => experiment(arg(1), arg(2))?,
        Some("bt") => bluetooth(&args[1..])?,
        Some("watch") => {
            let mut camera = connect(demo)?;
            print_status(&camera);
            println!("\nWatching for changes. Press Ctrl+C to stop.");
            let mut before = views(&camera);
            loop {
                std::thread::sleep(Duration::from_millis(500));
                camera.refresh()?;
                let now = views(&camera);
                for v in &now {
                    let old = before.iter().find(|b| b.code == v.code);
                    if old.map(|o| &o.text) != Some(&v.text) {
                        println!("{} -> {}", v.name, v.text);
                    }
                }
                before = now;
            }
        }
        Some("dump") => {
            let mut camera = connect(demo)?;
            let info = camera.info().clone();
            println!("model: {} {}", info.manufacturer, info.model);
            println!("firmware: {}", info.device_version);
            println!("link: {}", camera.link());
            println!("sony protocol: {}", camera.protocol());
            let hex = |codes: &[u16]| {
                codes
                    .iter()
                    .map(|c| format!("{c:04x}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            println!("operations: {}", hex(&info.operations));
            println!("events: {}", hex(&info.events));
            println!("\nproperties:");
            for p in camera.props() {
                println!(
                    "  {:04x} type={:04x} getset={:02x} enabled={} current={:?} form={:?}",
                    p.code, p.datatype, p.get_set, p.is_enabled, p.current, p.form
                );
            }
            let raw = camera.raw_props()?;
            println!("\nraw property data ({} bytes):", raw.len());
            for line in raw.chunks(32) {
                println!(
                    "  {}",
                    line.iter().map(|b| format!("{b:02x}")).collect::<String>()
                );
            }
        }
        _ => println!("{USAGE}"),
    }
    Ok(())
}

/// Guided tests on real hardware. Nothing here is used by the app.
fn experiment(which: Option<&str>, arg: Option<&str>) -> Result<()> {
    if which != Some("hdmi") {
        return Err(Error::Unsupported(
            "experiments: `alphactl experiment hdmi [seconds]`".into(),
        ));
    }
    let gap: u64 = arg.and_then(|a| a.parse().ok()).unwrap_or(5).clamp(1, 60);
    let mut camera = connect(false)?;
    let wait = |text: &str, seconds: u64| {
        println!("{text}");
        std::thread::sleep(Duration::from_secs(seconds));
    };
    println!(
        "This finds out whether the camera's HDMI picture depends on a computer asking\n\
         for live view. Watch the Cam Link picture and note what it shows at each step.\n"
    );
    wait(
        "Step 1 (15 s): connected, asking for nothing. HDMI: black or picture?",
        15,
    );
    match camera.experimental_live_view_frame() {
        Ok(size) => println!("  fetched one live view frame ({size} bytes)"),
        Err(e) => println!("  the camera refused a live view frame: {e}"),
    }
    wait(
        "Step 2 (15 s): after ONE live view frame. HDMI: black or picture?",
        15,
    );
    println!("Step 3 (60 s): one frame every {gap} s. HDMI: steady, flickering or black?");
    for _ in 0..(60 / gap) {
        match camera.experimental_live_view_frame() {
            Ok(size) => println!("  frame, {size} bytes"),
            Err(e) => println!("  refused: {e}"),
        }
        std::thread::sleep(Duration::from_secs(gap));
    }
    wait(
        "Step 4 (15 s): stopped asking again. HDMI: black or picture?",
        15,
    );
    println!("Done. Please report what HDMI showed in steps 1 to 4.");
    Ok(())
}

fn millis(arg: Option<&str>) -> Result<Duration> {
    let ms: u64 = arg
        .unwrap_or("500")
        .parse()
        .map_err(|_| Error::Unsupported("the hold time is a number of milliseconds".into()))?;
    Ok(Duration::from_millis(ms.min(10_000)))
}

fn parse_address(text: &str) -> Result<u64> {
    let hex: String = text.chars().filter(|c| !matches!(c, ':' | '-')).collect();
    match u64::from_str_radix(&hex, 16) {
        Ok(address) if hex.len() == 12 => Ok(address),
        _ => Err(Error::Unsupported(format!(
            "\"{text}\" is not a Bluetooth address; `alphactl bt scan` lists them"
        ))),
    }
}

fn bluetooth(args: &[String]) -> Result<()> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    let Some(first) = arg(0) else {
        println!("{USAGE}");
        return Ok(());
    };
    if first == "scan" {
        let found = ble::scan(6)?;
        if found.is_empty() {
            println!(
                "No Sony camera is advertising. Switch on Bluetooth Function and \
                 Bluetooth Rmt Ctrl in the camera's Network menu."
            );
        }
        for camera in found {
            println!(
                "{}  {}  (remote control {}, pairing screen {})",
                ble::format_address(camera.address),
                camera.name,
                if camera.advert.remote_enabled {
                    "on"
                } else {
                    "off"
                },
                if camera.advert.pairing_open {
                    "open"
                } else {
                    "closed"
                },
            );
        }
        return Ok(());
    }
    let address = parse_address(first)?;
    let action =
        arg(1).ok_or_else(|| Error::Unsupported(format!("missing an action\n\n{USAGE}")))?;
    let jog = match action {
        "zoom-in" => Some(Jog::ZoomTele),
        "zoom-out" => Some(Jog::ZoomWide),
        "focus-near" => Some(Jog::FocusNear),
        "focus-far" => Some(Jog::FocusFar),
        _ => None,
    };
    let button = match action {
        "rec" => Some(Button::Record),
        "c1" => Some(Button::C1),
        "afon" => Some(Button::AfOn),
        _ => None,
    };
    if jog.is_none() && button.is_none() && action != "shoot" {
        return Err(Error::Unsupported(format!(
            "\"{action}\" is not a Bluetooth action\n\n{USAGE}"
        )));
    }
    let mut remote = ble::connect(address)?;
    println!("Connected to {}.", remote.name());
    if let Some(jog) = jog {
        remote.start(jog, 0.5)?;
        std::thread::sleep(millis(arg(2))?);
        remote.stop(jog)?;
    } else if let Some(button) = button {
        remote.click(button)?;
    } else {
        remote.shoot()?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let demo = args.iter().any(|a| a == "--demo");
    args.retain(|a| a != "--demo");
    match run(&args, demo) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("alphactl: {e}");
            ExitCode::FAILURE
        }
    }
}
