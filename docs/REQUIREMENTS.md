# Requirements matrix

What AlphaControl has to do, where each feature can come from, and how far
along it is. The reference for "feature parity" is Sony's Imaging Edge Desktop
Remote. The reference camera is the ILCE-6100 (a6100) used as a webcam through
an HDMI capture device.

## How to read it

**Links**

| Column | Meaning |
| --- | --- |
| IED | Imaging Edge Desktop Remote offers it |
| USB a6100 | The a6100 offers it in USB "PC Remote" mode (from a real a6100 property listing, see [RESEARCH.md](RESEARCH.md)) |
| USB newer | Bodies from about 2020 on (ZV-E10, a7C, a7 IV, ...) offer it over USB |
| BT | Available through the camera's Bluetooth remote control |

**Status**

| Status | Meaning |
| --- | --- |
| Sim | Built and passing against the built-in simulated a6100. Not yet tried on a real camera. |
| Code | Built and compiles for Windows, but it can only run against real hardware. Untried. |
| Decoded | The app understands the setting and shows it when a camera reports it. No camera here reports it. |
| Planned | On the [roadmap](ROADMAP.md) |
| Idea | Possible, not scheduled |
| No | Deliberately left out, or the camera does not allow it |

**Nothing in this table has been verified on a real camera yet.** That is
milestone M2 on the roadmap.

## Principles (non-negotiable)

| ID | Requirement | Status |
| --- | --- | --- |
| P1 | Never request USB live view. The HDMI output is the picture; the app only reads and writes settings. | Sim (a test fails if the live view handle is ever requested) |
| P2 | Portable first: one executable, no registry entries. A portable copy writes only `AlphaControl.json` beside itself (plus photos you ask it to download). An installer is offered as well; the app knows which kind it is. | Sim |
| P3 | Lightweight: native window, no browser engine, no background service. | Sim |
| P4 | No driver changes. Works with the camera driver Windows already loads, so Imaging Edge keeps working. | Code |
| P5 | USB is the primary link (stable, low latency). Bluetooth only adds what USB cannot do, and USB is used whenever both can do the same thing. | Sim |
| P6 | When a setting is locked by the camera's mode, say why and what to change. Never fail silently. | Sim |
| P7 | No releases until the hardware checks pass. Nightly builds and releases are both started by hand. | In force |
| P8 | Windows x64 and ARM64, each as installer and portable zip, plus source. | Code (builds on CI; ARM64 never run) |

## Exposure

| ID | Feature | IED | USB a6100 | USB newer | BT | Status |
| --- | --- | --- | --- | --- | --- | --- |
| E1 | Shooting mode (read from the dial) | yes | read only | read only | no | Sim |
| E2 | Shutter speed | yes | stepped | direct | no | Sim |
| E3 | Aperture | yes | stepped | direct | no | Sim |
| E4 | ISO | yes | stepped | direct | no | Sim |
| E5 | Exposure compensation | yes | stepped | direct | no | Sim |
| E6 | Metering mode | yes | yes | yes | no | Sim |
| E7 | D-Range Optimizer / Auto HDR | yes | yes | yes | no | Sim |
| E8 | AE lock (AEL) | yes | yes | yes | no | Sim |
| E9 | Flash mode, flash compensation | yes | yes | yes | no | Sim |
| E10 | Flash exposure lock (FEL) | yes | yes | yes | no | Sim |
| E11 | Red-eye reduction, wireless flash | yes | no | yes | no | Decoded |

"Stepped" means the camera only accepts "one notch up" or "one notch down".
AlphaControl turns a chosen value into the right number of notches.

## Colour

| ID | Feature | IED | USB a6100 | USB newer | BT | Status |
| --- | --- | --- | --- | --- | --- | --- |
| C1 | White balance preset | yes | yes | yes | no | Sim |
| C2 | Colour temperature | yes | yes (when WB is "Colour temperature") | yes | no | Sim |
| C3 | WB shift amber-blue and green-magenta | yes | yes | yes | no | Sim |
| C4 | Auto white balance lock (AWBL) | yes | yes | yes | no | Sim |
| C5 | Picture effect | yes | yes | yes | no | Sim |
| C6 | Creative Style / Creative Look | yes | no | yes | no | Decoded |
| C7 | Picture Profile | yes | no (the a6100 has no picture profiles) | yes | no | Decoded |

## Focus

| ID | Feature | IED | USB a6100 | USB newer | BT | Status |
| --- | --- | --- | --- | --- | --- | --- |
| F1 | Focus mode (AF-S, AF-A, AF-C, DMF, MF) | yes | yes | yes | no | Sim |
| F2 | Focus area | yes | yes | yes | no | Sim |
| F3 | Autofocus now (half-press) | yes | yes | yes | yes | Sim (USB), Code (BT) |
| F4 | Manual focus near / far | yes | yes, in steps | yes | yes, held with speed | Sim (USB), Code (BT) |
| F5 | AF/MF hold | yes | yes | yes | no | Sim |
| F6 | AF-ON button | no | no | no | yes | Code |
| F7 | Focus status (focused / not focused) | yes | yes | yes | yes | Sim |
| F8 | Click-to-focus on the picture, focus magnifier | yes | needs live view | needs live view | no | No (breaks P1) |

## Zoom

| ID | Feature | IED | USB a6100 | USB newer | BT | Status |
| --- | --- | --- | --- | --- | --- | --- |
| Z1 | Zoom in / out, held (power zoom lens, Clear Image Zoom, digital zoom) | yes, on bodies that offer it | **no** | yes | **yes** | Sim (USB newer), Code (BT) |
| Z2 | Zoom speed | no | no | yes | yes | Sim |
| Z3 | Zoom position readout | yes, on bodies that offer it | no | yes | no | Decoded |
| Z4 | Zoom type setting (optical only, Clear Image, digital) | no | no | yes | no | Decoded |
| Z5 | Explain why zoom is unavailable and how to get it | no | n/a | n/a | n/a | Sim |

The a6100 has no zoom command over USB at all, which is why Bluetooth exists
in this project. See [RESEARCH.md](RESEARCH.md#zoom).

## Camera buttons and recording

| ID | Feature | IED | USB a6100 | USB newer | BT | Status |
| --- | --- | --- | --- | --- | --- | --- |
| B1 | Start / stop movie recording | yes | yes | yes | yes | Sim (USB), Code (BT) |
| B2 | Recording state | yes | yes | yes | yes | Sim |
| B3 | Take a still | yes | yes | yes | yes | Sim (USB), Code (BT) |
| B4 | C1 custom button (whatever is assigned to it in the camera menu) | no | no | no | yes | Code |
| B5 | Interval shooting | yes | unclear | yes | no | Idea |
| B6 | Bulb | yes | yes | yes | yes | Idea (not a webcam need) |

B4 is worth more than it looks: any function the camera lets you assign to C1
becomes a button in AlphaControl.

## Stills

| ID | Feature | IED | USB a6100 | USB newer | BT | Status |
| --- | --- | --- | --- | --- | --- | --- |
| S1 | Quality (RAW, RAW+JPEG, JPEG levels) | yes | yes (one combined setting) | yes (separate format and quality) | no | Sim |
| S2 | Image size, aspect ratio | yes | yes | yes | no | Sim |
| S3 | Drive mode | yes | yes | yes | no | Sim |
| S4 | Save stills to camera, computer or both | yes | yes | yes | no | Sim |
| S5 | Download stills to a folder | yes | yes | yes | no | Sim |
| S6 | File naming rules for downloads | yes | n/a | n/a | n/a | Idea |

## Camera status

| ID | Feature | IED | USB a6100 | USB newer | BT | Status |
| --- | --- | --- | --- | --- | --- | --- |
| T1 | Battery level | yes | yes | yes | newer bodies | Sim |
| T2 | Overheating warning | no | no | yes | no | Decoded |
| T3 | Card space / recording time left | yes | no | yes | no | Decoded |
| T4 | Movie file format and record setting | yes | no | yes | no | Decoded |
| T5 | Everything else the camera reports, raw | no | yes | yes | n/a | Sim |

## App

| ID | Feature | IED | Status |
| --- | --- | --- | --- |
| A1 | Finds the camera and reconnects by itself | no | Sim |
| A2 | Follows changes made on the camera | yes | Sim |
| A3 | Presets: save the current look, restore with one click | newer bodies only | Sim |
| A4 | Mode advice and lock reasons (P6) | no | Sim |
| A5 | Always on top | no | Sim |
| A6 | Demo camera, so the app can be explored without hardware | no | Sim |
| A7 | Command line tool (`alphactl`) for scripts, Stream Deck and bug reports | no | Sim |
| A8 | Bluetooth pairing from inside the app | n/a | Code |
| A9 | Global hotkeys (zoom, record, presets) while another app has focus | no | Planned |
| A10 | Compact strip / tray mode | no | Planned |
| A11 | Apply a preset automatically on connect | no | Planned |
| A12 | Built-in updater: checks GitHub releases on start (can be switched off), updates only when asked, and updates a portable copy in place and an installed copy through the installer | yes | Sim for the logic, Code for the Windows side (no release exists to update to yet) |
| A15 | Knows whether it is installed or portable, and keeps its settings accordingly | n/a | Sim |
| A13 | Several cameras at once | yes | Idea |
| A14 | Live view window | yes | No (breaks P1) |

## Bluetooth features outside the remote

The camera has other Bluetooth services. None of them is in scope yet.

| Feature | Notes | Status |
| --- | --- | --- |
| Location and time link | Meant for a phone to send GPS position and the time. On the a6100 it cannot be on at the same time as the remote control. | No |
| Camera control service (battery, power off, Wi-Fi hand-over) | Only on newer bodies. | Idea |
