<p align="center"><img src="apps/desktop/src-tauri/icons/128x128@2x.png" width="128" alt="DeskSpan icon"></p>

# DeskSpan

Use a phone, tablet, iPad or spare computer as a second screen for your Windows, macOS or Linux computer: **mirror** or **extend** your desktop over Wi-Fi or a cable, with touch and pen control and sound. Open the DeskSpan app on the phone or tablet (Android, iPhone, iPad): it shows up on the computer, and one click connects it. A browser works too, without the app.

Part of **DeskLab**, free tools by the same developer: [getdesklab.com](https://getdesklab.com/).

> **Status: early test version.** Downloads are on the [Releases](https://github.com/imjagdeep/DeskSpan/releases) page. Mirror and extend work over Wi-Fi and by cable, with sound, touch, pen, mouse and keyboard going back on Windows and macOS. The Android and iPhone apps are new and have not been tried on real devices yet.

## How it works

1. Open DeskSpan on the computer and press **Start sharing**.
2. On the phone or tablet, open the DeskSpan app and choose the computer, or scan the QR code (or open the link and type the 6-digit code).
3. Allow the device on the computer, optionally with control (touch, pen, mouse).
4. The device now shows your screen. Allowed devices reconnect by themselves.

The **Device Matrix** lists every device with its connection (`USB-TUNNEL`, `WIFI-5GHZ`, …), its latency and **Mirror**, **Extend** and **Disconnect**. The **Session Inspector** next to it shows resolution, codec, frame rate, bitrate, dropped frames, what the USB port and cable can do, and the log.

## Privacy and security

- Everything stays on your own network: no cloud, no account, no relay server. Video and input are encrypted by WebRTC.
- DeskSpan only listens while you share, and by default only on home/office network addresses and this computer (not VPNs or public addresses; you can turn VPNs on in Settings).
- Every new device needs the one-time QR link or code **and** your OK on the computer. Each allowed device gets its own key; the computer only stores a hash of it. Remove a device any time under Devices.
- Control of the computer is off for a device until you allow it.

## What works

| | Windows | macOS | Linux |
|---|---|---|---|
| Mirror a screen | yes | yes | yes |
| Extend (an extra monitor) | yes, with the [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver) (MIT, installed once with your OK) | yes | not yet |
| Touch, pen, mouse and scroll back | yes | yes (allow DeskSpan under Privacy & Security › Accessibility) | not yet |
| Android by USB cable | yes (USB debugging) | yes (USB debugging) | yes (USB debugging) |
| iPhone and iPad by USB cable | with Apple Devices or iTunes | yes | with usbmuxd |
| Sound | yes | yes | not yet |

A current browser is enough on the other device. DeskLab Link on the phone's home page also sends files to the computer's Downloads.

## Still to do

- Hardware encoding, and with it steady 60 and 120 fps ([how and in which order](docs/CAPTURE.md)).
- Linux: extend, control and sound.
- Signed Windows installer (SmartScreen).
- The iPhone and iPad app in the App Store.

## Develop

Layout, exact tools for every platform and commands: [docs/TOOLCHAINS.md](docs/TOOLCHAINS.md). Signing and releases: [docs/SIGNING.md](docs/SIGNING.md). Capture and extra displays: [docs/CAPTURE.md](docs/CAPTURE.md). Design: [packages/ui/SPEC.md](packages/ui/SPEC.md).

```sh
npm install
npm run tauri -w deskspan -- dev      # the app
npm test && cargo test --workspace    # tests
```

## Licence

MIT. Made by [Jagdeep Sandhu](https://github.com/imjagdeep).
