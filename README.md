# AlphaControl

A small desktop app for changing the settings of a Sony Alpha camera that is
being used as a webcam through an HDMI capture device such as a Cam Link 4K.

Sony's Imaging Edge Remote can do this too, but it always streams live view
over USB, which makes an a6100 run hot. AlphaControl talks to the camera in
the same "PC Remote" mode and simply never asks for the live view picture: it
reads and writes settings, and that is all. Your picture keeps coming from
HDMI.

![AlphaControl connected to the demo camera](docs/screenshot.png)

## Status

**First version, not yet tried on a real camera.** It was written against
the protocol as libgphoto2 implements it and against a property listing from
a real ILCE-6100, and it is tested end to end against a simulated a6100 that
is built in. The Windows connection compiles and follows Microsoft's
documented interface, but nobody has plugged a camera into it yet. See
[What still needs a real camera](#what-still-needs-a-real-camera).

## What it does

- Shutter speed, aperture, ISO and exposure compensation, by notch or from a list
- White balance, colour temperature, A-B and G-M shift, picture effect
- Metering, D-Range Optimizer, focus mode, focus area
- Hold-to-autofocus and manual focus nudges
- Start and stop movie recording, take a still, AE lock
- Presets: save the current look and bring it back with one click
- Everything else the camera reports, under "All settings"
- Follows changes made on the camera itself
- Reconnects by itself when the camera is switched back on
- Optional always-on-top window

What can be changed depends on the camera, not on this app. An a6100 does not
offer picture profiles or creative styles over USB, for example, and it locks
settings that its mode dial rules out (aperture in P mode, and so on). Locked
settings are greyed out.

## Using it

1. On the camera: **MENU > Setup > USB Connection > PC Remote**.
2. Plug the camera into the computer by USB and switch it on.
3. Close Imaging Edge Remote if it is open. Only one program can control the
   camera at a time.
4. Start AlphaControl. It finds the camera by itself.

No camera at hand? Click **Try the demo camera** to explore with a simulated
a6100.

### Windows

No driver needs to be installed or replaced. AlphaControl reaches the camera
through the camera driver Windows already loads for it, so Imaging Edge keeps
working when you want it.

Get the installer from the latest successful run of the
[CI workflow](../../actions/workflows/ci.yml) (artifact
`AlphaControl-windows`), or build it yourself as described below.

### Linux and macOS

The app builds and runs there and talks to the camera over raw USB. On Linux
the desktop's photo importer (gvfs) may grab the camera first; unmount the
camera in the file manager if connecting fails. On macOS the system's
`ptpcamerad` does the same and is harder to get rid of. Neither platform has
been a focus so far.

## Command line

`alphactl` does the same things from a terminal and is the quickest way to
find out what a camera says:

```
alphactl status              every setting and its value
alphactl set shutter 1/60
alphactl set iso 800
alphactl step fnumber -1
alphactl rec
alphactl dump                raw data for a bug report
alphactl --demo status       the same against the simulated camera
```

## Building

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 20 or newer
and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for
your system.

```
npm install
npm run tauri dev            # run the app
npm run tauri build          # build an installer
cargo test --workspace       # run the tests
cargo run -p alphacontrol-cli -- --demo status
```

Set `ALPHACONTROL_DEMO=1` to start on the demo camera and
`ALPHACONTROL_LOG=debug` to see what is said to the camera.

## How it works

```
src/                the window (Svelte)
src-tauri/          the desktop app: one camera thread, presets, settings
crates/core/        the camera protocol, no UI
  ptp.rs            PTP operations and datasets
  sony.rs           Sony's PC Remote extension: handshake, settings, buttons
  props.rs          what each setting is called and how its values read
  wpd.rs            Windows link (Windows Portable Devices, MTP extension)
  usb.rs            raw USB link (Linux, macOS)
  sim.rs            the simulated a6100
crates/cli/         alphactl
```

A Sony camera in PC Remote mode is driven by three vendor operations: read
all settings (`0x9209`), write a setting (`0x9205`) and operate a control
(`0x9207`). Live view is a separate object the host has to fetch frame by
frame. AlphaControl has no code that fetches it, and a test fails if any
operation ever references it.

Bodies from before 2020, the a6100 among them, do not accept a value for
shutter speed, aperture, ISO or exposure compensation. They only accept "n
notches up or down", and they list values they cannot actually select. So
AlphaControl jumps the estimated distance, reads back where the camera
landed, and walks the rest one notch at a time.

## What still needs a real camera

- The Windows link end to end. If the camera is found but will not connect,
  run `alphactl dump` and open an issue with the output.
- Whether leaving live view unrequested is enough to keep the a6100 cool.
  That is the premise of this project and it follows from how the protocol
  works, but it has not been measured.
- How fast the camera answers notches, which sets how snappy the exposure
  controls feel.
- The direction labels of the two white balance shift sliders.
- AE lock, which behaves as hold or toggle depending on a camera setting.

## Credits

The protocol knowledge comes from [libgphoto2](https://github.com/gphoto/libgphoto2)
(`camlibs/ptp2`), whose authors worked it out camera by camera. AlphaControl
does not include or link libgphoto2; it is an independent implementation.

AlphaControl is not affiliated with Sony.
