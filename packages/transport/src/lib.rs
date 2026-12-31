//! How DeskSpan reaches a screen.
//!
//! Everything above this crate speaks one protocol (deskspan-protocol) and one
//! picture format (WebRTC). What differs is the road:
//!
//! | Road | Pairing + signalling | Picture |
//! |---|---|---|
//! | Wi-Fi, network cable | TCP to this computer | UDP |
//! | USB, Android | `localhost` through `adb reverse` | TCP, same way |
//! | USB, iPhone/iPad | the app's own loopback through [`usbmux`] | TCP, same way |
//!
//! Both USB roads end at this computer's loopback address, so a [`Tunnel`]
//! only has to make chosen ports reachable from the device; the server and the
//! picture connection don't know which phone is on the other end.

pub mod adapt;
pub mod cable;
pub mod link;
pub mod usbmux;

use serde::Serialize;

/// A device seen on a USB cable by one of the tunnels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunnelDevice {
    /// USB serial number: matches the same device in [`cable::Report`].
    pub serial: String,
    pub name: String,
    pub state: TunnelState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TunnelState {
    /// Data goes over the cable.
    Ready,
    /// Plugged in, but the DeskSpan app isn't open on it.
    OpenApp,
    /// The device is asking its user (Trust / USB debugging).
    Allow,
    Offline,
}

/// Makes this computer's loopback ports reachable from devices on a cable.
/// Blocking calls are fine: the host runs them on a blocking thread.
pub trait Tunnel: Send + Sync {
    /// Look at the cable and keep `port` (the server) reachable.
    /// None: sharing stopped, let go of every device.
    fn tick(&self, port: Option<u16>);
    /// A picture connection opened this port.
    fn add_port(&self, port: u16);
    fn remove_port(&self, port: u16);
    fn devices(&self) -> Vec<TunnelDevice>;
}
