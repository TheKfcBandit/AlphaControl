# Roadmap

Milestones in order. Requirement ids (P1, Z1, ...) refer to
[REQUIREMENTS.md](REQUIREMENTS.md).

| Milestone | Goal | State |
| --- | --- | --- |
| M0 | Camera core, simulator, command line tool, CI | Done |
| M1 | Portable native app with USB primary and Bluetooth extended mode | Built, simulator-tested |
| M2 | Verified on a real a6100 | **Next. Needs the camera.** |
| M3 | Webcam workflow polish | Planned |
| M4 | Parity extras and newer bodies | Planned |
| M5 | First release | Planned, blocked on M2 |

## M0: foundation (done)

- Sony PC Remote protocol in Rust, with the Windows built-in camera driver as
  the transport (no driver swap) and raw USB elsewhere
- Simulated a6100 modelled on a real camera's property listing
- `alphactl` command line tool
- CI: format, lint and tests on Linux, tests and build on Windows

## M1: portable app, USB plus Bluetooth (built)

- Native single-file app, settings in one JSON file beside it (P2, P3)
- Layout that follows Imaging Edge Remote's grouping: exposure, colour,
  focus, zoom, camera buttons, presets, stills, status
- Lock reasons and mode advice (P6)
- Bluetooth remote link: zoom, focus hold, AF-ON, C1, record, shutter (P5)
- Pairing from inside the app
- Nightly builds, linked from the README (P7)

## M2: verified on a real a6100 (next)

Progress (2026-12-16, real a6100): Bluetooth control works, also in Movie
mode. With USB connected in Movie mode the camera blanks its HDMI output,
until the USB session is closed. This is camera behaviour and is documented
as a known limitation; the app does not work around it.

Everything in [HARDWARE-TESTING.md](HARDWARE-TESTING.md). In short:

1. USB: the camera is found, settings read and write, the camera stays cool
   because live view is never started.
2. Bluetooth: pairing works on Windows, zoom works, and it keeps working
   while USB PC Remote is connected.
3. Fix whatever the first two turn up.

Open questions this milestone answers:

| Question | Why it matters | If the answer is bad |
| --- | --- | --- |
| Does the Windows camera driver pass Sony's vendor commands through? | The whole no-driver-swap approach (P4) | Fall back to a WinUSB driver, as libgphoto2 needs |
| Does the a6100 accept Bluetooth remote commands while in USB PC Remote? | Zoom next to full USB control (P5, Z1) | Zoom only while USB control is paused, or through a wired Multi-port remote |
| Does Windows pair with the camera without a PIN prompt loop? | A8 | Document pairing through Windows Settings instead |
| Does a held zoom stop reliably when the link drops? | Safety of Z1 | Send short repeated bursts instead of one long hold |
| How does Clear Image Zoom behave in movie mode over Bluetooth? | Z1 with a prime or non-power-zoom lens | Document the limits |

## M3: webcam workflow polish

- Global hotkeys for zoom, record and presets (A9)
- Compact strip and tray mode (A10)
- Apply a chosen preset on connect (A11)
- Remember window position and size
- Collapse sections you do not use

## M4: parity extras and newer bodies

- Interval shooting (B5)
- File naming for downloaded stills (S6)
- Try a body with USB zoom and the newer protocol (ZV-E10 or later): the
  settings marked "Decoded" in the matrix
- Battery and power over the Bluetooth camera control service on bodies that
  have it

## M5: first release

Nothing is released before M2 passes. The machinery is in place
([RELEASING.md](RELEASING.md)):

- Done: release workflow, started by hand, that builds installers and
  portable zips for x64 and ARM64, writes checksums, tags and creates the
  GitHub release
- Done: nightly workflow, started by hand
- Done: built-in updater for installed and portable copies (A12, A15)

Still to decide or do before the first release:

- Choose a licence (none is set yet; this is the owner's decision)
- Try the installer, the uninstaller and one real update of each kind on
  Windows, on x64 and ARM64 (section 5 of the hardware checklist)
- `CHANGELOG.md`, written for users
- Decide about code signing. Unsigned builds trigger a Windows SmartScreen
  warning on first start

## How work is tracked

- This file and the requirements matrix are the plan. Update the Status
  column in the same commit that changes the feature.
- Work happens directly on `main`. Every push is tested; builds to download
  are started by hand.
- Bugs and hardware reports come in through the issue forms in
  `.github/ISSUE_TEMPLATE`. A bug report asks for `alphactl dump`, which is
  what is needed to reproduce a camera's behaviour in the simulator.
