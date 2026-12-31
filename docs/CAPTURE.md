# Capture, extra displays and encoding

How a picture gets from the desktop to a device, what each system allows, and what comes next. "Now" is what the code does; "next" is planned and not written.

```
display ──capture──▶ scale, NV12/I420 ──encode H.264──▶ WebRTC (SRTP) ──▶ device
   ▲                                                       │ UDP on Wi-Fi/LAN
   └── extra display (Extend)                              └ TCP through the USB tunnel
```

## Windows

**Capture. Now:** the `xcap` crate, one picture per frame. **Next:** DXGI Desktop Duplication directly.
- `IDXGIOutput1::DuplicateOutput` gives a GPU texture and only when something changed, with dirty areas and the pointer separately, so the encoder can read it without a trip through memory.
- One duplication per output and process. `DXGI_ERROR_ACCESS_LOST` is normal (resolution change, full-screen game, UAC, lock screen): make it again.
- The capture device must be on the adapter that drives the output. On laptops with two GPUs that decides which encoder can be used without copying.
- The secure desktop (UAC, sign-in) can't be captured by a normal program. DeskSpan shows a frozen picture then, on purpose.
- Windows.Graphics.Capture is the fallback, for example for single windows.

**Extra display. Now:** the open-source [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver), an IddCx driver, installed once with the user's OK (administrator). DeskSpan writes the size to its settings file and sets the number of displays over its pipe. One extended device at a time; others mirror.
**Its limits, and why not our own yet:**
- IddCx drivers are user-mode (UMDF 2) but still need a driver package signed through Microsoft's Hardware Dev Center, which needs an EV certificate and a company account.
- The driver owns the EDID and mode list. A device's exact size, density and 120 Hz have to be in that list before the display appears; changing it re-plugs the display and moves windows.
- An own driver would get finished frames straight from the swap chain (`IddCxSwapChainReleaseAndAcquireBuffer`), skipping Desktop Duplication: about one frame less delay. That is the reason to do it later.

## macOS

**Capture. Now:** a continuous ScreenCaptureKit stream (`SCStream`, macOS 14+), already scaled and in NV12, frames only when something changed; older frames are dropped while the encoder is busy. Before macOS 14: `xcap`.
- Needs Screen Recording permission. It belongs to the code signature: ad-hoc builds ask again after every build, and macOS asks for renewal from time to time.
- Protected video is black. The sign-in screen can't be captured.

**Extra display. Now:** `CGVirtualDisplay`, one per extended device, at that device's size.
- **A private class**: not in Apple's headers, no promise it stays. `available()` checks for it at run time; without it devices mirror and are told why. It also rules out the Mac App Store.
- A display lives as long as its object, on the main thread. If DeskSpan quits, it is gone and macOS moves the windows back.
- DriverKit has no public display family, so there is no supported way to write such a driver. The supported alternative is a dummy HDMI plug.

## iPhone, iPad and Android

They only receive. Decoding is by VideoToolbox and MediaCodec through WebRTC. The apps ask for no microphone; sound plays through the media channel.

## Encoding

**Now:** H.264 by Cisco's OpenH264, on the CPU, on every system. Free of patent fees because Cisco's own binary is downloaded at first use. The bitrate follows the slowest device's reported loss, round trip and dropped frames (`packages/transport/src/adapt.rs`).

**Next, in this order:** a small `Encoder` trait around what `video.rs` does today, then
1. **VideoToolbox** (Mac): takes ScreenCaptureKit's `CVPixelBuffer` as it is. `RealTime`, no frame reordering, `EnableLowLatencyRateControl`.
2. **Media Foundation** (Windows): one API that reaches NVENC, AMF and Quick Sync through each vendor's encoder, D3D11 textures in. Vendor SDKs only if it falls short.
3. **VA-API** (Linux).

OpenH264 stays as the fallback. 60 fps works today where the CPU keeps up; **120 fps depends on this step** and on a 120 Hz mode of the extra display.

## Cable

USB-C ports differ, so DeskSpan never assumes DisplayPort Alt Mode: the cable is a data link. A 60 W charging cable is usually USB 2.0 (480 Mbit/s), far above the 5 to 40 Mbit/s a picture needs. What matters is a steadier round trip than Wi-Fi.

| Device | Tunnel | Needs |
|---|---|---|
| Android | `adb reverse`: the computer's ports appear on the phone's own 127.0.0.1 | USB debugging on, "Allow" tapped once |
| iPhone, iPad | Apple's `usbmuxd`: the computer keeps spare connections open to the app, which uses them backwards (`packages/protocol/src/frame.rs`) | "Trust" tapped once, the DeskSpan app open; on Windows, Apple Devices or iTunes |

`packages/transport/src/cable.rs` tells *charge only*, *USB 2.0*, *USB 3.x* and *video* apart. Charge only can be seen on a Mac (the port reports a connection without data). Windows and Linux show nothing for such a cable, so there the app can only say that no device was found.

## Networks

Devices find the computer over mDNS (`_deskspan._tcp`), a QR code, or address and 6-digit code. Pictures go straight over UDP. There is no relay: if a guest network keeps devices apart, use the cable. A relay on the local network would be a separate program and isn't written.
