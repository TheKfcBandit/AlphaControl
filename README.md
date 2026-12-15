# AlphaControl

A small, portable Windows app for controlling a Sony Alpha camera that is
being used as a webcam through an HDMI capture device such as a Cam Link 4K.

Sony's Imaging Edge Remote can do this too, but it always streams live view
over USB, which makes an a6100 run hot. AlphaControl talks to the camera in
the same "PC Remote" mode and simply never asks for the live view picture: it
reads and writes settings, and that is all. Your picture keeps coming from
HDMI.

![AlphaControl connected to the demo camera](docs/screenshot.png)

## Download

**[Nightly build for Windows](https://nightly.link/TheKfcBandit/AlphaControl/workflows/ci/main/AlphaControl-windows.zip)**
(the latest successful build of `main`; there are no releases yet).

Unzip it anywhere and run `AlphaControl.exe`. That is the whole install:

- one executable, no installer, no runtime to install, no registry entries
- settings and presets live in `AlphaControl.json` next to the executable
- to remove it, delete the folder

If the folder is read-only, the settings file goes to
`%APPDATA%\AlphaControl` instead. The only other trace is the Bluetooth
pairing Windows keeps, if you use Bluetooth; Settings > Forget removes it.

Windows may show a SmartScreen warning on first start because the build is
not signed.

## Status

**Not yet tried on a real camera.** It is written against the protocol as
libgphoto2 implements it and against a property listing from a real
ILCE-6100, and it is tested end to end against a simulated a6100 that is
built in. The Windows USB and Bluetooth code compiles and follows
Microsoft's documented interfaces, but nobody has connected a camera to it.
[docs/HARDWARE-TESTING.md](docs/HARDWARE-TESTING.md) is the list of what
needs checking.

Project documents:

- [Requirements matrix](docs/REQUIREMENTS.md): every feature, compared with
  Imaging Edge Remote, per link, with its status
- [Roadmap](docs/ROADMAP.md)
- [Research notes](docs/RESEARCH.md): the protocols, and why zoom needs
  Bluetooth on an a6100

## Two links: USB first, Bluetooth for the rest

**USB is the main link.** It carries every setting, it is fast and it does
not drop. AlphaControl uses it for everything it can do.

**Bluetooth is the extended mode.** It makes AlphaControl act as Sony's
wireless remote commander, which adds the few things the a6100's USB mode
does not have:

| | USB | Bluetooth |
| --- | --- | --- |
| Shutter, aperture, ISO, exposure compensation | yes | no |
| White balance, colour, metering, DRO, focus mode and area | yes | no |
| Record, take a photo, autofocus | yes | yes |
| Manual focus | single steps | held, with speed |
| **Zoom** | **not on the a6100** (newer bodies: yes) | **yes** |
| C1 custom button, AF-ON | no | yes |
| Battery, recording state, follow changes made on the camera | yes | recording and focus state only |

Bluetooth is optional and off until you switch it on. With both connected,
the header shows a green USB chip and a blue BT chip, and controls that go
over Bluetooth are marked BT.

### About zoom

The a6100 has no zoom command in USB PC Remote mode, in any software. It does
zoom over Bluetooth: a power zoom lens zooms optically, and with any other
lens the camera's Clear Image Zoom or Digital Zoom is used (MENU > Zoom
Setting). On bodies that do have USB zoom (ZV-E10, a7C and later),
AlphaControl uses USB.

## What it does

- Shutter speed, aperture, ISO and exposure compensation, by notch or from a list
- White balance, colour temperature, A-B and G-M shift, AWB lock, picture effect
- Metering, D-Range Optimizer, focus mode, focus area
- Hold-to-autofocus, AF/MF hold, manual focus
- Zoom with adjustable speed
- Record, take a photo, AE lock, flash lock, C1 and AF-ON
- Presets: save the current look and bring it back with one click
- Photo settings: quality, size, aspect, drive mode, flash, where stills are saved
- Everything else the camera reports, under Camera status
- Follows changes made on the camera itself, reconnects by itself
- Optional always-on-top window

### Settings that depend on the camera's mode

The camera decides what can be changed. Aperture is locked in Shutter
priority, colour temperature is locked unless white balance is set to it,
stills settings are locked in Movie mode, almost everything is locked in
Auto. AlphaControl greys such settings out and says under them why, and what
to change on the camera. It also suggests Movie mode with Manual exposure
when the dial is somewhere less useful for a webcam.

## Using it

### USB

1. On the camera: **MENU > Setup > USB Connection > PC Remote**.
2. Connect the camera to the computer by USB and switch it on.
3. Close Imaging Edge Remote if it is open. Only one program can control the
   camera at a time.
4. Start AlphaControl. It finds the camera by itself.

No driver needs to be installed or replaced. AlphaControl reaches the camera
through the driver Windows already loads for it, so Imaging Edge keeps
working when you want it.

No camera at hand? Click **Try the demo camera** to explore with a simulated
a6100.

### Bluetooth

Pair once:

1. Camera: **MENU > Network > Bluetooth Settings > Bluetooth Function > On**.
2. Camera: **MENU > Network > Bluetooth Rmt Ctrl > On**.
3. Camera: **MENU > Network > Bluetooth Settings > Pairing**, and leave that
   screen open.
4. AlphaControl: **Settings > Use Bluetooth > Search for cameras > Pair**.
   Confirm on the camera if it asks.

After that the app reconnects by itself. Two things to know: while Bluetooth
Rmt Ctrl is on, the camera cannot link to a phone for location data, and it
does not go to sleep.

## Command line

`alphactl.exe` is in the same zip. It does the same things from a terminal,
which makes it usable from scripts and a Stream Deck, and it is the quickest
way to find out what a camera says:

```
alphactl status              every setting and its value
alphactl set shutter 1/60
alphactl set iso 800
alphactl step fnumber -1
alphactl rec
alphactl bt scan             cameras advertising over Bluetooth
alphactl bt 12:34:56:78:9A:BC zoom-in 800
alphactl dump                raw camera data, for bug reports
alphactl --demo status       the same against the simulated camera
```

## Building

Needs [Rust](https://rustup.rs). Nothing else.

```
cargo build --release -p alphacontrol -p alphacontrol-cli
cargo test --workspace
```

The executables land in `target/release`. On Linux and macOS the app builds
and talks to the camera over raw USB (no Bluetooth there yet); neither has
been a focus.

| Folder | What |
| --- | --- |
| `crates/core` | The camera: Sony's USB protocol, the Bluetooth remote, the simulator, the mode advice |
| `crates/app` | The window (`AlphaControl.exe`) |
| `crates/cli` | `alphactl` |
| `docs` | Requirements, roadmap, research, hardware checklist |

Every push to `main` is built and tested by CI, which is where the nightly
download comes from.

## Reporting a problem

Use the issue forms. For anything camera-related, include the output of
`alphactl dump`: it lists what the camera offers, without its serial number,
and is what is needed to reproduce the behaviour in the simulator.

## Thanks

The USB protocol knowledge comes from
[libgphoto2](https://github.com/gphoto/libgphoto2). The Bluetooth remote
protocol was worked out by the authors of
[freemote](https://github.com/coral/freemote) and
[alpharemote](https://github.com/Staacks/alpharemote), among others.
AlphaControl contains no code from these projects.

No licence has been chosen for AlphaControl yet.
