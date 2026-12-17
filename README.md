# AlphaControl

A portable Windows application for controlling a Sony Alpha camera used as a
webcam through an HDMI capture device.

An alternative to Sony's Imaging Edge Desktop, which streams live view over
USB and causes cameras to overheat. AlphaControl uses the same "PC Remote"
mode without requesting live view.

![AlphaControl connected to the demo camera](docs/screenshot.png)

## Download

Nightly builds are available as artifacts of the latest
[Nightly build](https://github.com/TheKfcBandit/AlphaControl/actions/workflows/nightly.yml)
run (GitHub login required).

| | x64 | ARM64 |
| --- | --- | --- |
| Portable | `AlphaControl-x64-portable` | `AlphaControl-arm64-portable` |
| Installer | `AlphaControl-x64-setup` | `AlphaControl-arm64-setup` |

| | Portable | Installer |
| --- | --- | --- |
| Install | Unzip and run `AlphaControl.exe` | Per user, no administrator rights |
| Settings and presets | `AlphaControl.json` beside the executable | `%APPDATA%\AlphaControl` |
| Removal | Delete the folder | Uninstaller, with optional removal of settings |

Builds are unsigned, so Windows SmartScreen may warn on first start. A
Bluetooth pairing, if used, is stored by Windows and removed with
Settings > Forget.

### Updates

AlphaControl checks GitHub for a newer release on start (optional). An update
is installed only on request: a portable copy replaces its files in place, an
installed copy runs the new installer. Downloads are verified against the
release's `SHA256SUMS.txt`.

## Features

- Shutter speed, aperture, ISO, exposure compensation
- White balance, colour temperature, A-B and G-M shift, AWB lock, picture effect
- Metering, D-Range Optimizer, focus mode, focus area
- Autofocus, AF/MF hold, manual focus
- Zoom with adjustable speed
- Record, photo, AE lock, flash lock, C1, AF-ON
- Presets, stored in the app or as files in a `presets` folder
- Still settings: quality, size, aspect ratio, drive mode, flash, save destination
- Full list of reported camera properties
- Follows changes made on the camera, reconnects automatically
- Mode-dependent settings are greyed out with the reason and the required change
- Always-on-top window, demo camera, command line tool

## Connections

USB is the primary link. Bluetooth is optional and adds the functions of
Sony's wireless remote commander. Controls sent over Bluetooth are marked BT.

| | USB | Bluetooth |
| --- | --- | --- |
| Shutter, aperture, ISO, exposure compensation | yes | no |
| White balance, colour, metering, DRO, focus mode and area | yes | no |
| Record, photo, autofocus | yes | yes |
| Manual focus | single steps | held, variable speed |
| Zoom | bodies from 2020 on | yes |
| C1 custom button, AF-ON | no | yes |
| Battery, camera state, changes made on the camera | yes | recording and focus state |

Zoom over Bluetooth drives a power zoom lens optically. Other lenses require
Clear Image Zoom or Digital Zoom (MENU > Zoom Setting).

## Setup

### USB

1. Camera: **MENU > Setup > USB Connection > PC Remote**.
2. Camera: **MENU > Network > Ctrl w/ Smartphone > Off**.
3. Connect the camera by USB and switch it on.
4. Close Imaging Edge Remote. Only one program can control the camera.
5. Start AlphaControl.

No driver installation is required. The standard Windows camera driver is
used, so Imaging Edge remains functional.

### Bluetooth

1. Camera: **MENU > Network > Bluetooth Settings > Bluetooth Function > On**.
2. Camera: **MENU > Network > Bluetooth Rmt Ctrl > On**.
3. Camera: **MENU > Network > Bluetooth Settings > Pairing**. Keep the screen open.
4. AlphaControl: **Settings > Use Bluetooth > Search for cameras > Pair**.

Pairing is required once. While Bluetooth Rmt Ctrl is on, the camera does not
enter power save and cannot use the smartphone location link.

## Camera mode

Some bodies blank the HDMI output in Movie mode while a USB PC Remote session
is open. Bluetooth does not affect HDMI.

| Configuration | HDMI output | Control |
| --- | --- | --- |
| Stills mode (P, A, S, M), USB | expected to remain on (unconfirmed) | full |
| Movie mode, Bluetooth only | on | zoom, focus, record, photo, C1, AF-ON |
| Movie mode, USB with apply on demand | interrupted while changes are sent | full, on request |

In a stills mode, set the still aspect ratio to 16:9 to match video framing.

### Apply on demand

**Settings > Use USB only when I press Apply.** Changes are collected in the
window. **Apply to camera** connects, sends them, reads the result and
disconnects. **Read from camera** refreshes the values without changing
them. Presets are applied the same way. Record, photo, focus and zoom use
Bluetooth in this mode.

## Recommended camera settings

[docs/CAMERA-SETTINGS.md](docs/CAMERA-SETTINGS.md) lists the camera menu
settings relevant to webcam use, with recommended values.

## Command line

`alphactl.exe` is included in both downloads.

```
alphactl status              all settings and values
alphactl set shutter 1/60
alphactl set iso 800
alphactl step fnumber -1
alphactl rec
alphactl bt scan             cameras advertising over Bluetooth
alphactl bt 12:34:56:78:9A:BC zoom-in 800
alphactl doctor              USB diagnosis when no camera is found
alphactl dump                raw camera data for bug reports
alphactl --demo status       run against the simulated camera
```

## Troubleshooting

**No camera connected.** Run `alphactl doctor`. A camera in PC Remote mode is
listed with Sony's vendor id `054c` and a still image interface. If it is
absent, set Ctrl w/ Smartphone to Off, use a data-capable cable, and power
cycle the camera.

**HDMI output black in Movie mode with USB connected.** See
[Camera mode](#camera-mode).

**Bluetooth does not pair.** The camera must show its Pairing screen with
Bluetooth Rmt Ctrl On. If Windows paired the camera previously, use
Settings > Forget and pair again.

## Building

Requires [Rust](https://rustup.rs).

```
cargo build --release -p alphacontrol -p alphacontrol-cli
cargo test --workspace
```

| Folder | Contents |
| --- | --- |
| `crates/core` | USB protocol, Bluetooth remote, simulator, mode advice |
| `crates/app` | Application window (`AlphaControl.exe`) |
| `crates/cli` | `alphactl` |
| `docs` | Project documentation |
| `installer` | Inno Setup script |

Linux and macOS builds connect over raw USB without Bluetooth and are not
maintained targets.

## Documentation

- [Recommended camera settings](docs/CAMERA-SETTINGS.md)
- [Requirements matrix](docs/REQUIREMENTS.md)
- [Roadmap](docs/ROADMAP.md)
- [Research notes](docs/RESEARCH.md)
- [Hardware test checklist](docs/HARDWARE-TESTING.md)
- [Builds and releases](docs/RELEASING.md)

## Reporting issues

Use the issue forms. Include the output of `alphactl dump` for camera-related
reports. It contains no serial number.

## Acknowledgements

USB protocol: [libgphoto2](https://github.com/gphoto/libgphoto2). Bluetooth
remote protocol: [freemote](https://github.com/coral/freemote) and
[alpharemote](https://github.com/Staacks/alpharemote). AlphaControl contains
no code from these projects.

No licence has been chosen yet.
