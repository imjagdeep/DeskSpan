//! What a USB cable is doing: only charging, slow data, fast data or video.
//!
//! Two sources, because neither knows everything:
//! * the USB devices the computer sees, with the speed each one settled on
//!   (`nusb`, all systems);
//! * on Apple silicon Macs, the USB-C ports themselves, which also know about
//!   a plug that carries no data at all. Windows has no public way to ask this,
//!   so there a power-only cable looks the same as no cable.
//!
//! The speed is what the computer, the cable and the device agreed on. A slow
//! result doesn't say which of the three is the limit, and the advice says so.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Data {
    /// Something is plugged in that carries no data.
    ChargeOnly,
    /// Up to 480 Mbit/s: what most 60 W charging cables carry.
    Usb2,
    /// 5 Gbit/s and up.
    Usb3,
    /// The port carries a native picture (DisplayPort).
    Video,
    /// A device is there, its speed isn't known.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cable {
    /// The device's USB serial number, or the port for a plug without data.
    pub id: String,
    pub name: String,
    pub data: Data,
    /// Settled speed in Mbit/s.
    pub mbps: Option<u32>,
    pub advice: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub cables: Vec<Cable>,
    /// Whether a plug without data can be told from an empty port here.
    pub sees_charge_only: bool,
}

/// One USB device, as far as this module cares.
struct Seen {
    vendor: u16,
    name: Option<String>,
    serial: Option<String>,
    mbps: Option<u32>,
    /// Has a camera/file (PTP/MTP), adb or Apple interface.
    phone_like: bool,
}

const APPLE: u16 = 0x05ac;
/// Makers of Android phones and tablets (USB vendor IDs).
const ANDROID: &[u16] = &[
    0x04e8, // Samsung
    0x18d1, // Google
    0x22b8, // Motorola
    0x2717, // Xiaomi
    0x2a70, // OnePlus
    0x22d9, // Oppo, realme
    0x2d95, // vivo
    0x0fce, // Sony
    0x12d1, // Huawei
    0x17ef, // Lenovo
    0x1004, // LG
    0x0b05, // Asus
    0x2ae5, // Fairphone
    0x2e04, // HMD, Nokia
    0x1949, // Amazon
    0x1bbb, // TCL, Alcatel
];

fn is_phone(d: &Seen) -> bool {
    let name = d.name.as_deref().unwrap_or_default();
    match d.vendor {
        APPLE => ["iPhone", "iPad", "iPod"].iter().any(|n| name.contains(n)),
        // These makers also sell keyboards, hubs and drives.
        v if ANDROID.contains(&v) => d.phone_like,
        _ => false,
    }
}

fn advice(data: Data) -> &'static str {
    match data {
        Data::ChargeOnly => "Power only: no data is getting through. This is normal for a charger. For a phone or tablet, use a cable that also carries data, and answer Trust or Allow on it.",
        Data::Usb2 => "USB 2.0: plenty for DeskSpan (up to 40 Mbit/s). Most 60 W charging cables, and many phones, stop at this speed.",
        Data::Usb3 => "USB 3: fast data.",
        Data::Video => "This port is sending a native picture (DisplayPort) to a monitor or adapter.",
        Data::Unknown => "Data works; the speed isn't known.",
    }
}

fn cable(id: String, name: String, data: Data, mbps: Option<u32>) -> Cable {
    Cable {
        id,
        name,
        data,
        mbps,
        advice: advice(data),
    }
}

fn from_device(d: Seen) -> Cable {
    let data = match d.mbps {
        None => Data::Unknown,
        Some(n) if n >= 5000 => Data::Usb3,
        Some(_) => Data::Usb2,
    };
    let name = d.name.unwrap_or_else(|| "Phone or tablet".into());
    cable(d.serial.unwrap_or_else(|| name.clone()), name, data, d.mbps)
}

/// Look now. Blocking, some tens of milliseconds.
pub fn look() -> Result<Report, String> {
    use nusb::MaybeFuture;
    let mut cables: Vec<Cable> = nusb::list_devices()
        .wait()
        .map_err(|e| format!("cannot list USB devices: {e}"))?
        .map(|d| Seen {
            vendor: d.vendor_id(),
            name: d.product_string().map(str::to_string),
            serial: d.serial_number().map(str::to_string),
            mbps: d.speed().and_then(mbps),
            phone_like: d
                .interfaces()
                .any(|i| i.class() == 6 || (i.class() == 0xff && i.subclass() == 0x42))
                || d.interfaces().any(|i| {
                    i.interface_string()
                        .is_some_and(|s| s.contains("MTP") || s.contains("ADB"))
                }),
        })
        .filter(is_phone)
        .map(from_device)
        .collect();
    let ports = ports();
    let sees_charge_only = ports.is_some();
    cables.extend(ports.unwrap_or_default());
    Ok(Report {
        cables,
        sees_charge_only,
    })
}

fn mbps(s: nusb::Speed) -> Option<u32> {
    match s {
        nusb::Speed::Low => Some(1),
        nusb::Speed::Full => Some(12),
        nusb::Speed::High => Some(480),
        nusb::Speed::Super => Some(5_000),
        nusb::Speed::SuperPlus => Some(10_000),
        _ => None,
    }
}

/// Plugs that carry power only, or video. None: this computer can't tell.
#[cfg(target_os = "macos")]
fn ports() -> Option<Vec<Cable>> {
    // The port classes of Apple silicon Macs; an Intel Mac has none of them.
    let mut found = false;
    let mut out = Vec::new();
    for class in [
        "AppleHPMInterfaceType10",
        "AppleHPMInterfaceType11",
        "AppleHPMInterfaceType12",
    ] {
        let ran = std::process::Command::new("/usr/sbin/ioreg")
            .args(["-a", "-r", "-d", "1", "-c", class])
            .output();
        let bytes = match ran {
            Ok(o) if o.status.success() => o.stdout,
            Ok(_) => continue,
            Err(e) => {
                tracing::warn!("cannot ask about the USB-C ports: {e}");
                return None;
            }
        };
        if let Some(c) = read_ports(&bytes) {
            found = true;
            out.extend(c);
        }
    }
    found.then_some(out)
}

#[cfg(not(target_os = "macos"))]
fn ports() -> Option<Vec<Cable>> {
    None
}

/// `ioreg -a` output → plugs without data, and video. None: no such port.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn read_ports(xml: &[u8]) -> Option<Vec<Cable>> {
    if xml.is_empty() {
        return None;
    }
    let list = plist::Value::from_reader(std::io::Cursor::new(xml)).ok()?;
    let ports = list.as_array().filter(|a| !a.is_empty())?;
    Some(
        ports
            .iter()
            .filter_map(|p| {
                let p = p.as_dictionary()?;
                let connected = p.get("ConnectionActive")?.as_boolean()?;
                let active: Vec<&str> = p
                    .get("TransportsActive")
                    .and_then(|t| t.as_array())
                    .map(|a| a.iter().filter_map(|v| v.as_string()).collect())
                    .unwrap_or_default();
                let kind = p
                    .get("PortTypeDescription")
                    .and_then(|v| v.as_string())
                    .unwrap_or("USB-C");
                let number = p
                    .get("PortNumber")
                    .and_then(|v| v.as_unsigned_integer())
                    .unwrap_or(0);
                let data = if !connected {
                    return None;
                } else if active.contains(&"DisplayPort") {
                    Data::Video
                } else if active.iter().any(|t| ["USB2", "USB3", "CIO"].contains(t)) {
                    // Data flows: the USB device list says more.
                    return None;
                } else {
                    Data::ChargeOnly
                };
                Some(cable(
                    format!("{kind}-{number}"),
                    format!("{kind} port {number}"),
                    data,
                    None,
                ))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(vendor: u16, name: &str, mbps: u32, phone_like: bool) -> Seen {
        Seen {
            vendor,
            name: Some(name.into()),
            serial: Some("S1".into()),
            mbps: Some(mbps),
            phone_like,
        }
    }

    #[test]
    fn only_phones_and_tablets_count() {
        assert!(is_phone(&seen(APPLE, "iPad", 480, false)));
        assert!(!is_phone(&seen(APPLE, "Magic Keyboard", 12, false)));
        assert!(is_phone(&seen(0x04e8, "SAMSUNG_Android", 480, true)));
        assert!(!is_phone(&seen(0x04e8, "Portable SSD T7", 10_000, false)));
        assert!(!is_phone(&seen(0x1234, "Camera", 480, true)));
    }

    #[test]
    fn speed_decides_the_kind() {
        let kind = |m| from_device(seen(APPLE, "iPad", m, false)).data;
        assert_eq!(kind(480), Data::Usb2);
        assert_eq!(kind(5_000), Data::Usb3);
        assert_eq!(kind(10_000), Data::Usb3);
    }

    fn port(connected: bool, active: &[&str]) -> Vec<u8> {
        let list: String = active
            .iter()
            .map(|a| format!("<string>{a}</string>"))
            .collect();
        format!(
            r#"<?xml version="1.0"?><plist version="1.0"><array><dict>
            <key>ConnectionActive</key><{connected}/>
            <key>PortNumber</key><integer>2</integer>
            <key>PortTypeDescription</key><string>USB-C</string>
            <key>TransportsActive</key><array>{list}</array></dict></array></plist>"#
        )
        .into_bytes()
    }

    #[test]
    fn a_mac_port_tells_power_from_data_and_video() {
        let data = |c, a: &[&str]| {
            read_ports(&port(c, a))
                .unwrap()
                .into_iter()
                .map(|c| (c.name, c.data))
                .collect::<Vec<_>>()
        };
        let named = |d| vec![("USB-C port 2".to_string(), d)];
        assert_eq!(data(false, &[]), vec![]);
        assert_eq!(data(true, &["CC"]), named(Data::ChargeOnly));
        assert_eq!(data(true, &["CC", "USB2"]), vec![]);
        assert_eq!(
            data(true, &["CC", "USB3", "DisplayPort"]),
            named(Data::Video)
        );
        assert_eq!(read_ports(b""), None);
    }

    #[test]
    fn looking_works_on_this_computer() {
        // What is plugged in differs; it must answer without failing.
        let r = look().unwrap();
        println!("{r:#?}");
    }
}
