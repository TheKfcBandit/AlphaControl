# Protocol notes

Technical reference for maintaining the camera links.

## USB: Sony PC Remote

- Protocol reference: [libgphoto2](https://github.com/gphoto/libgphoto2),
  `camlibs/ptp2`. AlphaControl does not link libgphoto2.
- Windows: commands are sent through the standard camera driver (WPD), so no
  driver replacement is required and Imaging Edge remains functional.
  Linux and macOS: raw USB through `nusb`.
- Bodies using version 2.00 of Sony's extension accept shutter speed,
  aperture, ISO and exposure compensation only as single steps up or down.
- Live view is a separate request (object handle `0xFFFFC002`). It is never
  sent. A test fails if the simulator receives it.
- The simulator (`crates/core/src/sim.rs`) is modelled on a property listing
  of a real ILCE-6100.

## Zoom

- USB zoom is control `0xD2DD` (Zoom Operation). Bodies released before 2020
  do not offer it. On those, zoom is available through Bluetooth.
- `0xD214` is the predicted maximum still file size, not a zoom position.
- Newer bodies report zoom state in `0xD25B` (zoom possible), `0xD25C`
  (magnification × 1000), `0xD25F` (zoom setting) and `0xD260` (zoom type).

## Bluetooth remote

The camera acts as the receiver for Sony's wireless remote commander. No
existing library covers this protocol with pairing control, so it is
implemented in `crates/core/src/ble` on the Windows Bluetooth API.

- Service `8000FF00-FF00-FFFF-FFFF-FFFFFFFFFFFF`. Commands are written to
  characteristic `FF01`; status arrives as notifications on `FF02`.
- Buttons are two bytes, `01` and a code. The odd code presses, the even
  code below it releases.

  | Button | Press | Release |
  | --- | --- | --- |
  | Shutter half | `07` | `06` |
  | Shutter full | `09` | `08` |
  | Record | `0F` | `0E` |
  | AF-ON | `15` | `14` |
  | C1 | `21` | `20` |

- Held controls are three bytes: `02`, a code and a speed (`10` to `7F`).
  Release is the even code below with speed `00`.

  | Control | Hold | Release |
  | --- | --- | --- |
  | Zoom tele | `45` | `44` |
  | Zoom wide | `47` | `46` |
  | Focus near | `6B` | `6A` |
  | Focus far | `6D` | `6C` |

- Status notifications report focus acquired, shutter and recording state.
- The camera advertises with Sony's company id `0x012D`. The advertisement
  states whether the Pairing screen is open and whether remote control is
  enabled.
- A write refused with error `0x90` means Bluetooth Rmt Ctrl is off, or the
  computer was paired as a phone.

Constraints:

- Buttons only. Settings cannot be read or changed over Bluetooth.
- Bonding is required and must be started from the camera's Pairing screen.
- Bluetooth Rmt Ctrl disables the phone location link and power save.
- Held controls are released automatically when the link or the button is
  lost.

## Known camera behaviour

- ILCE-6100 and ILCE-6400, Movie mode: HDMI output is disabled while a USB
  PC Remote session is open. Stills modes keep it on. Bluetooth does not
  affect HDMI.
