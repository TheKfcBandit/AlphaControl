//! AlphaControl core: remote control of Sony Alpha cameras in "PC Remote"
//! mode, without ever requesting live view.

pub mod advice;
pub mod ble;
pub mod codec;
pub mod error;
pub mod props;
pub mod ptp;
pub mod sim;
pub mod sony;
pub mod usb;
#[cfg(windows)]
pub mod wpd;

pub use error::{Error, Result};
pub use props::{describe, PropertyView};
pub use sony::{SetOutcome, SonyCamera};

/// A camera we could connect to.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct CameraEntry {
    /// Pass this to [`open`].
    pub id: String,
    pub name: String,
}

/// Id of the built-in simulated a6100.
pub const DEMO_ID: &str = "demo";
/// Id of the simulated body that also has a power zoom over USB.
pub const DEMO_ZOOM_ID: &str = "demo-zoom";

/// Cameras currently plugged in.
///
/// On Windows the camera is reached through the system's own camera driver
/// (WPD), so nothing has to be installed. Raw USB is the fallback there and
/// the only route elsewhere.
pub fn list() -> Vec<CameraEntry> {
    let mut found = Vec::new();
    #[cfg(windows)]
    match wpd::list() {
        Ok(devices) => found.extend(devices.into_iter().map(|d| CameraEntry {
            id: d.id,
            name: d.name,
        })),
        Err(e) => log::warn!("could not list Windows portable devices: {e}"),
    }
    match usb::list() {
        Ok(devices) => found.extend(devices.into_iter().map(|d| CameraEntry {
            id: d.id,
            name: d.name,
        })),
        Err(e) => log::warn!("could not list USB devices: {e}"),
    }
    found
}

/// A plain-text account of what the computer sees, for when no camera is
/// found. Contains device names and USB ids, no serial numbers.
pub fn diagnose() -> String {
    let mut out = String::new();
    let mut sony_usb = 0;
    out.push_str("Sony USB devices:\n");
    match usb::describe_sony_devices() {
        Ok(devices) => {
            // Sony also makes keyboards, controllers and audio gear; a device
            // that is only a HID or audio device is not the camera.
            sony_usb = devices
                .iter()
                .filter(|d| {
                    !["interfaces [03/", "interfaces [01/", "driver HidUsb"]
                        .iter()
                        .any(|other| d.contains(other))
                })
                .count();
            if sony_usb < devices.len() {
                out.push_str(
                    "  (HID and audio devices above are other Sony gadgets, not the camera)\n",
                );
            }
            for d in &devices {
                out.push_str(&format!("  {d}\n"));
            }
            if devices.is_empty() {
                out.push_str("  none\n");
            }
        }
        Err(e) => out.push_str(&format!("  could not list: {e}\n")),
    }
    #[allow(unused_mut)]
    let mut sony_wpd = 0;
    #[cfg(windows)]
    {
        out.push_str("Windows portable devices:\n");
        match wpd::list_all() {
            Ok(devices) => {
                for d in &devices {
                    let path = d.id.to_lowercase();
                    let ids = path
                        .find("vid_")
                        .map(|i| path[i..].chars().take(17).collect::<String>())
                        .unwrap_or_else(|| "not USB".into());
                    if path.contains("vid_054c") {
                        sony_wpd += 1;
                    }
                    out.push_str(&format!("  \"{}\" ({ids})\n", d.name));
                }
                if devices.is_empty() {
                    out.push_str("  none\n");
                }
            }
            Err(e) => out.push_str(&format!("  could not list: {e}\n")),
        }
    }
    out.push_str("\nWhat this means: ");
    out.push_str(if sony_usb == 0 && sony_wpd == 0 {
        "the computer does not see a Sony camera on USB at all. In PC Remote mode an \
         a6100 shows up as 054c:0d14. Check that the cable \
         carries data (many USB cables only charge), that MENU > Network > Ctrl w/ \
         Smartphone is Off, and switch the camera off and on after changing USB \
         Connection to PC Remote. The camera's screen shows a USB or PC Remote icon \
         when a computer is talking to it."
    } else if cfg!(windows) && sony_wpd == 0 {
        "the camera is on USB, but Windows has not attached its camera (MTP) driver, \
         so AlphaControl cannot reach it. The driver name above says what is attached \
         instead. Please send this output."
    } else {
        "a Sony device is visible. If AlphaControl still does not connect, close \
         Imaging Edge Remote and send this output with `alphactl dump`."
    });
    out.push('\n');
    out
}

/// Connect to a camera from [`list`], or to the simulator for [`DEMO_ID`].
pub fn open(id: &str) -> Result<SonyCamera> {
    if id == DEMO_ID || id == DEMO_ZOOM_ID {
        let (sim, handle) = if id == DEMO_ID {
            sim::SimCamera::a6100()
        } else {
            sim::SimCamera::with_usb_zoom()
        };
        sim::register_demo(handle);
        return SonyCamera::connect(Box::new(sim));
    }
    if id.starts_with("usb:") {
        return SonyCamera::connect(Box::new(usb::UsbTransport::open(id)?));
    }
    #[cfg(windows)]
    {
        SonyCamera::connect(Box::new(wpd::WpdTransport::open(id)?))
    }
    #[cfg(not(windows))]
    {
        Err(Error::NoDevice)
    }
}

/// Connect to the first camera that accepts us.
pub fn open_first() -> Result<SonyCamera> {
    let mut last_error = Error::NoDevice;
    for entry in list() {
        match open(&entry.id) {
            Ok(camera) => return Ok(camera),
            Err(e) => {
                log::debug!("{}: {e}", entry.name);
                last_error = e;
            }
        }
    }
    Err(last_error)
}

/// Print log messages to stderr. Meant for the command line tool and for
/// troubleshooting the app (`ALPHACONTROL_LOG=debug`).
pub fn log_to_stderr(level: log::LevelFilter) {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            eprintln!(
                "[{}] {}",
                record.level().as_str().to_lowercase(),
                record.args()
            );
        }
        fn flush(&self) {}
    }
    static LOGGER: Stderr = Stderr;
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(level);
    }
}
