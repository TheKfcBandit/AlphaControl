# Hardware test checklist

AlphaControl has only ever run against its built-in simulator. This list is
what needs trying on a real camera before anything is called a release
(milestone M2 in the [roadmap](ROADMAP.md)).

Report results with the "Hardware test report" issue form, or just paste
this list with notes. For anything that fails, attach the output of:

```
set ALPHACONTROL_LOG=debug
alphactl dump > dump.txt
```

The dump lists the model, firmware version and settings. It does not include
the serial number.

## Setup

- Camera: ILCE-6100, HDMI to the Cam Link 4K as usual
- MENU > Setup > USB Connection > **PC Remote**
- USB cable to the PC, Imaging Edge Remote closed
- Download the portable nightly build, unzip it anywhere, run `AlphaControl.exe`

## 1. USB connection

| # | Check | Expected |
| --- | --- | --- |
| 1.1 | Start AlphaControl with the camera on | Header shows ILCE-6100 and a green USB chip within a few seconds |
| 1.2 | `alphactl status` in a terminal | Lists settings; first line says protocol 2.00 |
| 1.3 | HDMI picture in OBS or the Camera app | Unchanged. No "PC Remote" overlay that was not there before |
| 1.4 | Leave it connected for 30 minutes | No overheating warning. The camera is no warmer than without AlphaControl |
| 1.5 | Switch the camera off and on | The app says disconnected, then reconnects by itself |
| 1.6 | Start Imaging Edge Remote after closing AlphaControl | Works as before (no driver was changed) |

1.4 is the reason this project exists. If the camera still runs hot, note
whether Camera status > "USB live view" ever shows anything but "Available".

## 2. Settings over USB

Mode dial on Movie, exposure mode Manual, unless stated.

| # | Check | Expected |
| --- | --- | --- |
| 2.1 | Shutter + and - | One notch per click, value follows |
| 2.2 | Pick a shutter value from the list | Walks there and stops on it |
| 2.3 | Aperture, ISO, exposure comp. the same way | Same |
| 2.4 | White balance presets | Picture changes |
| 2.5 | WB "Colour temperature", then the Kelvin slider | Picture changes; slider is locked with a reason for other presets |
| 2.6 | WB shift A-B and G-M | Picture tint changes |
| 2.7 | Focus mode, focus area | Follow on the camera screen |
| 2.8 | Autofocus (hold) | Focuses; status shows Focused |
| 2.9 | Focus mode MF, then Near / Far | Focus moves a step per click |
| 2.10 | Record, then Stop | Recording starts and stops; REC shows in the header |
| 2.11 | Change something on the camera body | The app follows within a second or two |
| 2.12 | Turn the dial to Auto, then to a stills mode | Locked settings grey out with a sentence saying why; a tip suggests Movie mode |
| 2.13 | Save a preset, change settings, click the preset | Settings return |

## 3. Bluetooth

On the camera: MENU > Network > Bluetooth Settings > Bluetooth Function
**On**, and MENU > Network > **Bluetooth Rmt Ctrl On**.

| # | Check | Expected |
| --- | --- | --- |
| 3.1 | `alphactl bt scan` | Lists the camera with "remote control on" |
| 3.2 | Camera on its Pairing screen; in the app: Settings > Use Bluetooth > Search > Pair | Pairs, blue BT chip in the header. Note any Windows or camera prompt |
| 3.3 | Zoom section, hold Tele and Wide (power zoom lens, or Clear Image Zoom switched on) | Zooms while held, stops on release |
| 3.4 | Zoom speed slider at both ends | Speed changes |
| 3.5 | **Same as 3.3 with USB PC Remote connected at the same time** | Works. This is the open question |
| 3.6 | C1 and AF-ON buttons | Do what those buttons do on the camera |
| 3.7 | Focus mode MF: hold Near / Far | Focus moves smoothly |
| 3.8 | Close and reopen the app | Bluetooth reconnects without pairing again |
| 3.9 | Switch the camera off while holding zoom | App reports the link lost; after power on, zoom is not stuck |
| 3.10 | Unplug USB, keep Bluetooth | The Bluetooth-only view appears with zoom, focus, record and photo |

## 4. Portable behaviour

| # | Check | Expected |
| --- | --- | --- |
| 4.1 | Look in the folder after first run | `AlphaControl.exe`, `alphactl.exe`, `AlphaControl.json`. Nothing else |
| 4.2 | Move the folder somewhere else and start again | Settings and presets come along |
| 4.3 | Delete the folder | Nothing of the app is left, apart from the Bluetooth pairing in Windows (Settings > Forget removes it) |
| 4.4 | Task Manager while idle | Note memory and CPU |

## 5. Installer and updates

These need no camera.

| # | Check | Expected |
| --- | --- | --- |
| 5.1 | Run the setup exe | Installs without an administrator prompt; Start menu entry; app starts |
| 5.2 | Settings > Updates in the installed copy | Says "Installed"; settings path is under `%APPDATA%\AlphaControl` |
| 5.3 | Settings > Updates in the portable copy | Says "Portable"; settings path is beside the exe |
| 5.4 | Check now, before any release exists | "You have the latest release." |
| 5.5 | Uninstall from Windows Settings | Asks about removing settings; nothing is left in the install folder |
| 5.6 | On an ARM64 PC: the arm64 installer and portable zip | Both start; Updates says arm64 |
| 5.7 | Once two releases exist: update an older portable copy | Files replaced in place, app restarts on the new version, settings kept |
| 5.8 | Once two releases exist: update an older installed copy | Installer runs with a progress window, app restarts on the new version |
