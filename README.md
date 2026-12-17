# AlphaControl

A lightweight application for controlling a Sony Alpha camera used as a
webcam through an HDMI capture device.

An alternative to Sony's Imaging Edge Desktop, which streams live view over
USB and causes cameras to overheat. AlphaControl uses the same "PC Remote"
mode without requesting live view.

<img src="docs/screenshot.png" alt="AlphaControl connected to the simulated camera" width="380">

## Download

Nightly builds are the artifacts of the latest
[Nightly build](https://github.com/TheKfcBandit/AlphaControl/actions/workflows/nightly.yml)
run (GitHub login required).

| Platform | Nightly | Release |
| --- | --- | --- |
| Windows | Portable: x64, ARM64 | Portable and installer: x64, ARM64 |
| Linux | x64 | x64, ARM64 |
| macOS | ARM64 | ARM64, x64 |

| | Windows | Linux | macOS |
| --- | :---: | :---: | :---: |
| USB control | ✅ | ✅ | ✅ |
| Bluetooth control | ✅ | ❌ | ❌ |
| Built-in updater | ✅ | ❌ | ❌ |
| Tested with a camera | ✅ | ❌ | ❌ |

Builds are unsigned.

<details>
<summary>Windows</summary>

| | Portable | Installer |
| --- | --- | --- |
| Install | Unzip and run `AlphaControl.exe` | Per user, no administrator rights |
| Settings and presets | `AlphaControl.json` beside the executable | `%APPDATA%\AlphaControl` |
| Removal | Delete the folder | Uninstaller, with optional removal of settings |

SmartScreen may warn on first start. A Bluetooth pairing is stored by
Windows and removed with **Settings > Forget**.

</details>

<details>
<summary>Linux</summary>

```sh
tar -xzf AlphaControl-*-linux-*.tar.gz
cd AlphaControl-*-linux-*
sudo cp 70-alphacontrol.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger
./AlphaControl
```

The udev rule grants the logged-in user access to Sony USB devices.
Requires glibc 2.35 or later, OpenSSL 3 and OpenGL. Settings are stored in
`AlphaControl.json` beside the executable.

</details>

<details>
<summary>macOS</summary>

```sh
tar -xzf AlphaControl-*-macos-*.tar.gz
xattr -dr com.apple.quarantine AlphaControl-*-macos-*/AlphaControl.app
open AlphaControl-*-macos-*/AlphaControl.app
```

Requires macOS 11 or later. Settings are stored in
`~/Library/Application Support/AlphaControl`.

</details>

### Updates

AlphaControl checks GitHub for a newer release on start (optional). On
Windows, an update is installed on request: a portable copy replaces its
files in place, an installed copy runs the new installer. Downloads are
verified against the release's `SHA256SUMS.txt`. On Linux and macOS, the
notification links to the release page.

## Setup

### USB

1. Camera: **MENU > Setup > USB Connection > PC Remote**.
2. Camera: **MENU > Network > Ctrl w/ Smartphone > Off**.
3. Connect the camera by USB and switch it on.
4. Close Imaging Edge Remote. Only one program can control the camera.
5. Start AlphaControl.

No driver installation is required on Windows. The standard camera driver is
used, so Imaging Edge remains functional.

### Bluetooth (Windows)

1. Camera: **MENU > Network > Bluetooth Settings > Bluetooth Function > On**.
2. Camera: **MENU > Network > Bluetooth Rmt Ctrl > On**.
3. Camera: **MENU > Network > Bluetooth Settings > Pairing**. Keep the screen open.
4. AlphaControl: **Settings > Enable Bluetooth > Search for cameras > Pair**.

Pairing is required once.

> [!NOTE]
> While Bluetooth Rmt Ctrl is on, the camera does not enter power save and
> cannot use the smartphone location link.

## Features

USB is the primary link. Bluetooth is optional and adds the functions of
Sony's wireless remote commander. Controls sent over Bluetooth are marked BT.

| Function | USB | Bluetooth |
| --- | :---: | :---: |
| Shutter speed, aperture, ISO, exposure compensation | ✅ | ❌ |
| White balance, colour temperature, A-B and G-M shift | ✅ | ❌ |
| Metering, D-Range Optimizer, picture effect | ✅ | ❌ |
| Focus mode, focus area | ✅ | ❌ |
| AE lock, AWB lock, flash lock | ✅ | ❌ |
| Still settings: quality, size, aspect ratio, drive mode, flash | ✅ | ❌ |
| Battery level, camera state, changes made on the camera | ✅ | ❌ |
| Record, photo, autofocus | ✅ | ✅ |
| Manual focus, single steps | ✅ | ❌ |
| Manual focus, held with variable speed | ❌ | ✅ |
| Zoom | ✅ ¹ | ✅ ² |
| C1 custom button, AF-ON | ❌ | ✅ |

¹ Bodies from 2020 on.<br>
² Requires a power zoom lens, or Clear Image Zoom or Digital Zoom
(**MENU > Zoom Setting**).

Also included:

- Presets, stored in the application or as files in a `presets` folder
- Settings locked by the current camera mode are greyed out, with the reason
  and the required change
- Automatic reconnection
- Always-on-top window
- Simulated camera for trying the application without hardware
- Command line tool, `alphactl`

<details>
<summary>Command line</summary>

`alphactl` is included in every download.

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

</details>

## Recommended camera settings

[docs/CAMERA-SETTINGS.md](docs/CAMERA-SETTINGS.md) lists the camera menu
settings relevant to webcam use, with recommended values.

## Troubleshooting

<details>
<summary>No camera connected</summary>

Run `alphactl doctor`. A camera in PC Remote mode is listed with Sony's
vendor id `054c` and a still image interface. If it is absent:

- Set **Ctrl w/ Smartphone** to **Off**.
- Use a data-capable USB cable.
- Power cycle the camera.
- Linux: install the udev rule (see [Download](#download)).
- Close other programs that use the camera.

</details>

<details>
<summary>HDMI output is black in Movie mode while USB is connected</summary>

A limitation of the camera, reported for the a6100 and a6400: in Movie mode
the HDMI output is disabled while a USB PC Remote session is open. It
returns when the session is closed (**Settings > Disconnect**). It cannot be
changed from the computer. Options:

- Movie mode with Bluetooth for zoom, focus and record. Connect USB only to
  change settings: click the **USB** indicator in the title row to connect
  and disconnect. Disable **Settings > Connect automatically** so the
  application does not open a USB session on start.
- A stills mode (P, A, S, M) with USB connected. See
  [Stills mode over HDMI](docs/CAMERA-SETTINGS.md#stills-mode-over-hdmi) for
  the settings this requires and its limits.

</details>

<details>
<summary>Stills mode: black bars, exposure changes not visible, no continuous autofocus</summary>

See [Stills mode over HDMI](docs/CAMERA-SETTINGS.md#stills-mode-over-hdmi).

</details>

<details>
<summary>Bluetooth does not pair</summary>

The camera must show its Pairing screen with **Bluetooth Rmt Ctrl** set to
**On**. If Windows paired the camera previously, use **Settings > Forget**
and pair again.

</details>

<details>
<summary>A setting is greyed out</summary>

The camera locks settings depending on its mode. The reason and the required
change are shown below the setting.

</details>

<details>
<summary>Zoom is unavailable over USB</summary>

Bodies released before 2020 have no USB zoom command. Use Bluetooth.

</details>

## Reporting issues

Use the [issue forms](https://github.com/TheKfcBandit/AlphaControl/issues/new/choose).
Include the output of `alphactl dump` for camera-related reports. It contains
no serial number.

## Development

Requires [Rust](https://rustup.rs). Linux additionally requires `libssl-dev`
and `pkg-config`.

```sh
cargo build --release -p alphacontrol -p alphacontrol-cli
cargo test --workspace
```

| Path | Contents |
| --- | --- |
| `crates/core` | USB protocol, Bluetooth remote, simulator, mode advice |
| `crates/app` | Application window |
| `crates/cli` | `alphactl` |
| `installer` | Inno Setup script (Windows) |
| `packaging` | Linux udev rule |
| `docs` | Documentation |

| Workflow | Trigger | Output |
| --- | --- | --- |
| Tests | Push, pull request | Test results |
| Nightly build | Manual | Build artifacts |
| Release | Manual | GitHub release |

- [Builds and releases](docs/RELEASING.md)
- [Protocol notes](docs/PROTOCOL.md)

## Acknowledgements

USB protocol: [libgphoto2](https://github.com/gphoto/libgphoto2). Bluetooth
remote protocol: [freemote](https://github.com/coral/freemote) and
[alpharemote](https://github.com/Staacks/alpharemote). AlphaControl contains
no code from these projects.

No licence has been chosen yet.
