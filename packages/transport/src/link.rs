//! Which road a connected screen is on, for the badge next to its name.

use serde::Serialize;
use std::net::IpAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Link {
    /// Through a [`crate::Tunnel`].
    Usb,
    /// This computer is on Wi-Fi; the band is its own, not the device's.
    #[serde(rename = "wifi-2.4")]
    Wifi24,
    #[serde(rename = "wifi-5")]
    Wifi5,
    #[serde(rename = "wifi-6")]
    Wifi6,
    /// Wi-Fi, band not known.
    Wifi,
    /// This computer is on a network cable, or it can't tell.
    Lan,
}

/// The road for a connection that arrived on `local` (this computer's end).
/// Blocking; on Linux and Windows it may start a small system tool.
pub fn of(local: IpAddr) -> Link {
    if local.is_loopback() {
        return Link::Usb;
    }
    let interface = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .find(|i| i.ip() == local)
        .map(|i| i.name);
    match interface {
        Some(name) => wifi(&name).unwrap_or(Link::Lan),
        None => Link::Lan,
    }
}

/// None: this interface isn't Wi-Fi.
#[cfg(target_os = "macos")]
fn wifi(interface: &str) -> Option<Link> {
    use objc2_core_wlan::{CWChannelBand, CWWiFiClient};
    // SAFETY: plain property reads on the shared client, which is documented
    // as usable from any thread; every returned object is retained.
    unsafe {
        let i = CWWiFiClient::sharedWiFiClient().interface()?;
        if i.interfaceName()?.to_string() != interface {
            return None;
        }
        Some(match i.wlanChannel().map(|c| c.channelBand()) {
            Some(CWChannelBand::Band2GHz) => Link::Wifi24,
            Some(CWChannelBand::Band5GHz) => Link::Wifi5,
            Some(CWChannelBand::Band6GHz) => Link::Wifi6,
            _ => Link::Wifi,
        })
    }
}

#[cfg(target_os = "linux")]
fn wifi(interface: &str) -> Option<Link> {
    let base = std::path::Path::new("/sys/class/net").join(interface);
    if !base.join("wireless").exists() && !base.join("phy80211").exists() {
        return None;
    }
    let mut cmd = std::process::Command::new("iw");
    cmd.args(["dev", interface, "info"]);
    Some(tool(cmd).and_then(|t| band(&t)).unwrap_or(Link::Wifi))
}

/// Windows names the interface by its friendly name, and `netsh` lists the
/// Wi-Fi ones with theirs.
#[cfg(windows)]
fn wifi(interface: &str) -> Option<Link> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = std::process::Command::new("netsh");
    cmd.args(["wlan", "show", "interfaces"])
        .creation_flags(CREATE_NO_WINDOW);
    let text = tool(cmd)?;
    text.lines()
        .any(|l| {
            l.split_once(':')
                .is_some_and(|(_, v)| v.trim() == interface)
        })
        .then(|| band(&text).unwrap_or(Link::Wifi))
}

#[cfg(any(windows, target_os = "linux"))]
fn tool(mut cmd: std::process::Command) -> Option<String> {
    let out = cmd.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The band in `netsh wlan show interfaces` ("Band : 5 GHz") or
/// `iw dev … info` ("channel 36 (5180 MHz)").
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn band(text: &str) -> Option<Link> {
    let from_mhz = |mhz: f64| match mhz as u32 {
        2400..=2500 => Some(Link::Wifi24),
        4900..=5924 => Some(Link::Wifi5),
        5925..=7125 => Some(Link::Wifi6),
        _ => None,
    };
    text.lines().find_map(|line| {
        let words: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
            .filter(|w| !w.is_empty())
            .collect();
        words.windows(2).find_map(|w| {
            let n: f64 = w[0].replace(',', ".").parse().ok()?;
            match w[1].trim_end_matches(',') {
                "MHz" => from_mhz(n),
                "GHz" if n < 3.0 => Some(Link::Wifi24),
                "GHz" if n < 5.9 => Some(Link::Wifi5),
                "GHz" => Some(Link::Wifi6),
                _ => None,
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_is_the_cable() {
        assert_eq!(of("127.0.0.1".parse().unwrap()), Link::Usb);
        assert_eq!(of("203.0.113.9".parse().unwrap()), Link::Lan);
    }

    #[test]
    fn reads_the_band() {
        let netsh = "    Name                   : Wi-Fi\n    Band                   : 5 GHz\n    Channel                : 44\n    Receive rate (Mbps)    : 866.7\n";
        assert_eq!(band(netsh), Some(Link::Wifi5));
        assert_eq!(band("    Band : 2,4 GHz\n"), Some(Link::Wifi24));
        let iw = "\tchannel 37 (6135 MHz), width: 160 MHz, center1: 6185 MHz\n";
        assert_eq!(band(iw), Some(Link::Wifi6));
        assert_eq!(band("\twidth: 80 MHz\n"), None);
    }
}
