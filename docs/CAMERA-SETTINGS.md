# Recommended camera settings

Camera menu settings relevant to using a Sony Alpha body as a webcam with
AlphaControl. Menu names follow the 2019 to 2020 APS-C menu layout; other
bodies use similar names in different places. Items marked "app" can be
changed from AlphaControl over USB. All others are set on the camera.

## Required

| Menu | Setting | Value | Purpose |
| --- | --- | --- | --- |
| Setup | USB Connection | PC Remote | USB control |
| Network | Ctrl w/ Smartphone | Off | Required for USB PC Remote |
| Network | Bluetooth Function | On | Bluetooth control |
| Network | Bluetooth Rmt Ctrl | On | Bluetooth control. Disables power save and the location link |
| Network | Airplane Mode | Off | Bluetooth control |

## Recommended

| Menu | Setting | Value | Reason |
| --- | --- | --- | --- |
| Setup | Auto Power OFF Temp. | High | Prevents early thermal shutdown during long sessions |
| Setup | HDMI Settings > HDMI Info. Display | Off | Clean HDMI output without icons or menus |
| Setup | HDMI Settings > HDMI Resolution | Auto or 1080p | 1080p if the capture device loses the signal |
| Setup | USB Power Supply | On, or Off with a dummy battery | Power source |
| Setup | Display Quality | Standard | Lower power use |
| Movie | File Format | XAVC S HD | HD produces less heat than 4K |
| Movie | Record Setting | 30p or 60p | Sets the HDMI frame rate |
| Movie | Exposure Mode | Manual Exposure | Constant exposure and depth of field |
| Movie | Auto Slow Shutter | Off | Prevents frame rate drops in low light |
| Movie | Proxy Recording | Off | Not needed |
| Movie | Marker Display | Off | Clean output |
| Shutter/SteadyShot | SteadyShot | Off on a tripod | Not needed when mounted |
| Zoom | Zoom Setting | ClearImage Zoom | Enables zoom with lenses without a zoom motor |
| Display | Grid Line, Zebra, Peaking | Off | Clean output while HDMI Info. Display is On |
| Custom Operation | Audio signals | Off | Silences focus beeps |
| Custom Operation | Custom Key (movie) > C1 | as required | AlphaControl can press C1 over Bluetooth |

## Picture

| Menu | Setting | Value | Reason | Set from |
| --- | --- | --- | --- | --- |
| Color/WB | White Balance | Preset or colour temperature | Auto shifts with scene content | app |
| Color/WB | DRO/Auto HDR | D-Range Optimizer | Lifts shadows | app |
| Color/WB | Creative Style | Standard, Neutral or Portrait | Preference | camera |
| Color/WB | Picture Effect | Off | | app |
| Exposure | ISO | Auto with an upper limit, or fixed | Noise control | app |
| Exposure | Metering Mode | Multi | | app |
| Exposure | Face Priority in Multi Metering | On | Exposes for the face | camera |
| AF | Focus Mode | Continuous AF | | app |
| AF | Focus Area | Wide | Works with face detection | app |
| AF | Face/Eye AF Set. > Face/Eye Priority in AF | On | | camera |
| Movie | AF drive speed | Normal | | camera |
| Movie | AF Tracking Sens. | Standard | | camera |
| Quality | Aspect Ratio | 16:9 when using a stills mode | Matches video framing | app |

## Stills mode over HDMI

Some bodies disable HDMI output in Movie mode while a USB PC Remote session
is open. In a stills mode (P, A, S, M) the output stays on, with these
settings:

| Symptom | Menu | Setting | Value |
| --- | --- | --- | --- |
| Black bars left and right | Quality/Image Size | Aspect Ratio | 16:9 (app) |
| Exposure changes not visible | Display/Auto Review | Live View Display | Setting Effect ON |
| Autofocus only on half-press | AF | Pre-AF | On |
| Autofocus only on half-press | AF | Focus Mode | Continuous AF (app) |

Limits that settings do not remove:

- The stills preview is output at a lower quality than the movie feed.
- Pre-AF keeps focus roughly current but is not movie autofocus. Tracking is
  active only while the shutter is half-pressed.
- Movie-only settings (Record Setting, Auto Slow Shutter, movie exposure
  mode) do not apply.

For full video quality, use Movie mode with Bluetooth and connect USB only to
change settings.

## Not relevant to webcam use

Playback, flash, still quality and size, drive mode, bracketing, interval
shooting, file and folder numbering, audio recording.

## Storing the configuration

Camera Settings 1 > Memory stores the complete configuration, including menu
items AlphaControl cannot reach, for recall from the mode dial (MR) on bodies
that have it. AlphaControl presets store the settings marked "app".
