# AlphaControl

A small, portable Windows app for controlling a Sony Alpha camera that is
being used as a webcam through an HDMI capture device.

Alternative to Sony's Imaging Edge Desktop, which streams live view
over USB, causing cameras to overheat. AlphaControl talks to the camera in
the same "PC Remote" mode.

![AlphaControl connected to the demo camera](docs/screenshot.png)

## Download

No releases yet. Nightly builds are made by hand from `main`: open the latest
run of the [Nightly build workflow](https://github.com/TheKfcBandit/AlphaControl/actions/workflows/nightly.yml)
and take an artifact from the bottom of the page (needs a GitHub login):

| | x64 | ARM64 |
| --- | --- | --- |
| Portable | `AlphaControl-x64-portable` | `AlphaControl-arm64-portable` |
| Installer | `AlphaControl-x64-setup` | `AlphaControl-arm64-setup` |

**Portable:** unzip and run `AlphaControl.exe`.

- settings and presets live in `AlphaControl.json` next to the executable
- to remove it, delete the folder

**Installer:** installs for the current user, no administrator rights.

- settings and presets live in `%APPDATA%\AlphaControl`
- the uninstaller offers to remove them

The app knows which kind it is (Settings > Updates). The only other trace
is the Bluetooth pairing Windows keeps, if you use Bluetooth; Settings >
Forget removes it.

Windows may show a SmartScreen warning on first start because the builds are
not signed.

### Updates

On start, AlphaControl asks GitHub whether a newer release exists (can be
switched off). Nothing is downloaded until you choose **Update**:

- a portable copy replaces its own files in place
- an installed copy downloads and runs the new installer

Downloads must come from this repository's releases and match the release's
`SHA256SUMS.txt`. Nightly builds update to the next release.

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
- [Releasing](docs/RELEASING.md): how nightly builds and releases are made

## Two links: USB first, Bluetooth for the rest

**USB is the main link.** It carries every setting, it is fast and it does
not drop. AlphaControl uses it for everything it can do.

**Bluetooth extended mode.** AlphaControl act as Sony's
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

Bluetooth is optional and off until you switch it on. Controls that go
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
- Presets: save the current look and bring it back with one click; keep them
  as files in a `presets` folder next to the settings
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

## Which camera mode to use

Seen on a real a6100: with the dial on **Movie**, the camera blanks its HDMI
output as soon as a program opens the USB PC Remote connection. Bluetooth
does not have this effect. So pick one of these:

| Setup | HDMI picture | What you can control |
| --- | --- | --- |
| Dial on a stills mode (M, A, S, P), USB connected | expected to stay on; please confirm on your camera | everything |
| Dial on Movie, Bluetooth only | stays on | zoom, focus, record, photo, C1, AF-ON |
| Dial on Movie, USB with **apply on demand** | blanks only for the moment a change is sent | everything, sent when you press Apply |

For a stills mode as a webcam: set the still aspect ratio to 16:9 so the
framing matches video, and use M with ISO Auto or a fixed ISO for a steady
look. AlphaControl shows all settings in every mode and says which ones the
current mode locks.

### Apply on demand

Settings > **Use USB only when I press Apply**. The app then stays off USB.
You change values in the window, and **Apply to camera** connects, sends them,
reads the result back and disconnects. **Read from camera** does the same
without changing anything. Presets work the same way: one press, one short
connection. Record, photo, focus and zoom go over Bluetooth in this mode.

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

`alphactl.exe` comes with both the zip and the installer. It does the same things from a terminal,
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

Install [Rust](https://rustup.rs).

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
| `installer` | The Inno Setup script |

Every push is tested by CI. Downloads are built by the nightly and release
workflows, which are started by hand; see
[docs/RELEASING.md](docs/RELEASING.md).

## Troubleshooting

**"No camera connected" although the cable is in.** Run `alphactl doctor`. A
camera in PC Remote mode shows as `054c:0d14`. If no such line appears, the
PC does not see the camera: check that MENU > Network > Ctrl w/ Smartphone is
Off, try a cable that carries data, and switch the camera off and on.

**The HDMI picture goes black in Movie mode while USB is connected (a6100).**
Seen on a real a6100: with the mode dial on Movie, the camera stops sending
its picture over HDMI once AlphaControl opens the USB PC Remote connection.
This is being investigated (`alphactl experiment hdmi`). Until it is solved:

- Run on Bluetooth only, with the USB cable unplugged. You keep zoom, focus,
  record, photo, C1 and AF-ON. You lose everything that only USB carries:
  changing exposure, white balance, colour, focus mode and area, presets,
  battery level, and the app following changes made on the camera.
- Try a stills mode on the dial (M, A, S or P). Whether HDMI stays on there
  with USB connected has not been tested yet.

**Bluetooth will not pair.** The camera must be showing its Pairing screen,
and Bluetooth Rmt Ctrl must be On. If Windows paired the camera earlier in a
different way, use Settings > Forget in AlphaControl and pair again.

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
