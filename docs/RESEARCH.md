# Research notes

Where the facts behind AlphaControl come from, and what was ruled out.

## USB: Sony "PC Remote"

- Protocol reference: [libgphoto2](https://github.com/gphoto/libgphoto2),
  `camlibs/ptp2`. AlphaControl does not link libgphoto2. On Windows,
  libgphoto2 needs the camera's driver replaced (Zadig/WinUSB), and that
  breaks Imaging Edge. AlphaControl sends the same commands through the
  camera driver Windows already loads.
- The a6100 identifies as `054c:0d14` in PC Remote mode and speaks the older
  version 2.00 of Sony's extension. Shutter speed, aperture, ISO and exposure
  compensation cannot be set to a value; the camera only takes "one notch up
  or down".
- What an a6100 really offers was taken from a full property listing of a
  real ILCE-6100 attached to libgphoto2 issue 943. The built-in simulator is
  modelled on that listing.
- Live view is a separate request (object handle `0xFFFFC002`). Settings work
  without it, and AlphaControl never sends it.

## Zoom

- Sony's USB zoom command is control `0xD2DD` ("Zoom Operation"). The real
  a6100 listing does not contain it. Neither does the a6400's. ZV-E10, a7C
  and RX100 VII listings do.
- libgphoto2 labels `0xD214` "Zoom". Sony's newer documentation describes that
  property as the predicted maximum file size, and its values on the a6100
  behave like a size, not a zoom position. AlphaControl shows it as "Largest
  expected still file".
- Newer bodies report zoom state in `0xD25B` (zoom possible), `0xD25C`
  (magnification, times 1000), `0xD25F` (zoom setting) and `0xD260` (zoom
  type). AlphaControl decodes these when a camera sends them.
- Conclusion: over USB an a6100 cannot zoom, whatever software is used. It
  can zoom through its Bluetooth remote control and through wired Multi-port
  remotes.

## Bluetooth

### Does an existing library do it?

| Candidate | Bluetooth? | Notes |
| --- | --- | --- |
| libgphoto2 | No | Its ports are USB, PTP/IP (Wi-Fi, Ethernet) and serial. No Bluetooth port exists. |
| Sony Camera Remote SDK | No | USB and network only. |
| Imaging Edge Desktop | No | USB, and Wi-Fi on newer bodies. |
| Sony's phone apps | Not usable | They use Bluetooth for the location link and to set up Wi-Fi. Closed, phone only. |
| [coral/freemote](https://github.com/coral/freemote) | Yes | Open hardware remote. Good protocol notes. Firmware, not a PC library. |
| [Staacks/alpharemote](https://github.com/Staacks/alpharemote) | Yes | Android app. GPL-3, so its code was not used; only protocol facts were cross-checked. |
| btleplug (Rust BLE library) | Transport only | Cross-platform, but offers no control over pairing, and the camera insists on being bonded. |

So there is no library to adopt. The protocol is small, and AlphaControl
implements it directly (`crates/core/src/ble`), on top of Windows' own
Bluetooth API so that pairing can be driven from the app.

### The remote control protocol

The camera behaves like the receiver for Sony's RMT-P1BT remote commander.

- Service `8000FF00-FF00-FFFF-FFFF-FFFFFFFFFFFF`
- Commands are written to characteristic `FF01`, status arrives as
  notifications on `FF02`
- Buttons are two bytes: `01` and a code. The odd code presses and the even
  code below it releases. Shutter half `07`/`06`, shutter full `09`/`08`,
  record `0F`/`0E`, AF-ON `15`/`14`, C1 `21`/`20`
- Held controls are three bytes: `02`, a code, a speed. Zoom tele `45`, zoom
  wide `47` (speed `10` to `7F`), focus near `6B`, focus far `6D`. Release is
  the even code below with speed `00`, for example `02 44 00`
- Status notifications report focus acquired, shutter and recording state
- The camera advertises with Sony's company id `0x012D`. The advertisement
  says whether the pairing screen is open and whether remote control is on
- A write refused with error `0x90` means remote control is off in the
  camera's menu, or the computer was paired as a phone instead of a remote

### Limits that shape the design

- **Buttons only.** Bluetooth cannot read or change exposure, colour or any
  other setting. That is why USB stays the primary link.
- **Bonding is required**, and it must be started from the camera's own
  pairing screen (Network > Bluetooth Settings > Pairing).
- **Remote control and the phone location link exclude each other** on the
  a6100. Switching on "Bluetooth Rmt Ctrl" switches the location link off.
- **Latency.** Bluetooth commands take noticeably longer than USB ones and
  the link can drop. Held controls are released automatically when the app
  loses the link or the button.
- **Unverified:** whether the a6100 honours Bluetooth remote commands while a
  USB PC Remote session is open. Sony's documentation does not say.

### Other Bluetooth features of the camera

| Feature | Service | Use for a webcam setup |
| --- | --- | --- |
| Location and time from a phone | `8000DD00-...` | None. Excludes the remote on the a6100. |
| Camera control: battery, power off, Wi-Fi hand-over | `8000CC00-...` | Battery without USB would be nice. Newer bodies only. |

### What only Bluetooth can do on an a6100

1. Zoom, with a power zoom lens or with Clear Image Zoom / digital zoom
2. Press C1, and so trigger any function assigned to it in the camera menu
3. Press AF-ON
4. Hold manual focus moving at a chosen speed (USB only has single steps)

## Imaging Edge Desktop Remote, as the parity target

Its window is built from these panels, and AlphaControl's sections follow
them:

- Shooting buttons: shutter, movie, AF, AEL, FEL, AWB lock, interval
- Main: shooting mode (read only), shutter speed, aperture, ISO, exposure
  compensation, flash compensation
- Sub: file format, quality, size, aspect, save destination, drive mode,
  white balance, focus area, metering, DRO, focus mode, flash mode, creative
  look
- Focus: AF/MF switch, near and far steps
- Live view, with click-to-focus and the magnifier. This is the part
  AlphaControl leaves out on purpose
