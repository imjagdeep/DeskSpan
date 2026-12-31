//! iPhone and iPad by USB cable.
//!
//! Apple's own USB service (`usbmuxd`: part of macOS, comes with "Apple
//! Devices" or iTunes on Windows, a package on Linux) can open a connection
//! from the computer to a port on the device, never the other way round. See
//! `deskspan_protocol::frame` for how that is turned into a tunnel: we keep a
//! few spare connections open to the app, and the app uses one up whenever it
//! wants to reach us.
//!
//! No jailbreak, no driver, nothing for the user to install on a Mac; the
//! device only has to trust the computer and have DeskSpan open.

use crate::{Tunnel, TunnelDevice, TunnelState};
use deskspan_protocol::frame::{parse_tunnel_open, tunnel_hello, TUNNEL_HEADER, TUNNEL_PORT};
use plist::{Dictionary, Value};
use std::collections::{BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

/// Spare connections per device: signalling and the picture each use one, and
/// a used one is replaced at once.
const SPARES: usize = 3;
/// The largest answer we accept from the service.
const MAX_REPLY: usize = 4 << 20;
const TIMEOUT: Duration = Duration::from_secs(4);
/// Between tries while the app isn't open.
const RETRY: Duration = Duration::from_secs(2);

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// The service, on this system.
async fn service() -> std::io::Result<Box<dyn Io>> {
    #[cfg(unix)]
    let s = tokio::net::UnixStream::connect("/var/run/usbmuxd").await?;
    #[cfg(windows)]
    let s = TcpStream::connect((Ipv4Addr::LOCALHOST, 27015)).await?;
    Ok(Box::new(s))
}

fn request(kind: &str) -> Dictionary {
    let mut d = Dictionary::new();
    d.insert("MessageType".into(), kind.into());
    d.insert("ClientVersionString".into(), "DeskSpan".into());
    d.insert("ProgName".into(), "DeskSpan".into());
    d
}

/// Header: length, version 1, type 8 (property list), tag; little-endian.
fn encode(d: Dictionary) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    Value::Dictionary(d)
        .to_writer_xml(&mut body)
        .map_err(|e| format!("usbmux request: {e}"))?;
    let mut out = Vec::with_capacity(body.len() + 16);
    for n in [body.len() as u32 + 16, 1, 8, 1] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&body);
    Ok(out)
}

async fn ask<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    d: Dictionary,
) -> Result<Dictionary, String> {
    let io = |e: std::io::Error| format!("Apple's USB service: {e}");
    s.write_all(&encode(d)?).await.map_err(io)?;
    let mut head = [0u8; 16];
    s.read_exact(&mut head).await.map_err(io)?;
    let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
    if !(16..=MAX_REPLY).contains(&len) {
        return Err(format!("Apple's USB service: odd reply of {len} bytes"));
    }
    let mut body = vec![0u8; len - 16];
    s.read_exact(&mut body).await.map_err(io)?;
    plist::from_bytes::<Value>(&body)
        .map_err(|e| format!("Apple's USB service: {e}"))?
        .into_dictionary()
        .ok_or_else(|| "Apple's USB service: odd reply".into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Attached {
    id: u64,
    serial: String,
}

fn attached(reply: &Dictionary) -> Vec<Attached> {
    let Some(list) = reply.get("DeviceList").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| {
            let p = v.as_dictionary()?.get("Properties")?.as_dictionary()?;
            // The service also lists devices it reaches over Wi-Fi.
            if p.get("ConnectionType")?.as_string()? != "USB" {
                return None;
            }
            Some(Attached {
                id: p.get("DeviceID")?.as_unsigned_integer()?,
                serial: p.get("SerialNumber")?.as_string()?.to_string(),
            })
        })
        .collect()
}

async fn list() -> Result<Vec<Attached>, String> {
    // No service: no Apple device was ever plugged in here.
    let Ok(mut s) = service().await else {
        return Ok(Vec::new());
    };
    Ok(attached(&ask(&mut s, request("ListDevices")).await?))
}

/// Why a connection to the device didn't open.
enum Refused {
    /// Nothing listens there: the app is closed.
    NotOpen,
    Other(String),
}

/// Turn a connection to the service into one to a port on the device.
async fn connect_on<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    device: u64,
    port: u16,
) -> Result<(), Refused> {
    let mut d = request("Connect");
    d.insert("DeviceID".into(), device.into());
    // The port goes in network byte order inside an ordinary number.
    d.insert("PortNumber".into(), u64::from(port.to_be()).into());
    let reply = ask(s, d).await.map_err(Refused::Other)?;
    match reply.get("Number").and_then(Value::as_unsigned_integer) {
        Some(0) => Ok(()),
        Some(3) => Err(Refused::NotOpen),
        n => Err(Refused::Other(format!("the device didn't answer ({n:?})"))),
    }
}

struct Device {
    id: u64,
    state: TunnelState,
    task: tokio::task::JoinHandle<()>,
}

struct Shared {
    /// The server's port, and the open picture connections'.
    port: Mutex<Option<u16>>,
    ports: Mutex<BTreeSet<u16>>,
    devices: Mutex<HashMap<String, Device>>,
    carried: AtomicU64,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Shared {
    /// The app may only reach DeskSpan's own ports, not the whole computer.
    fn allowed(&self, port: u16) -> bool {
        *locked(&self.port) == Some(port) || locked(&self.ports).contains(&port)
    }

    fn set_state(&self, serial: &str, state: TunnelState) {
        if let Some(d) = locked(&self.devices).get_mut(serial) {
            d.state = state;
        }
    }
}

/// Every iPhone and iPad on a cable.
pub struct Usbmux {
    shared: Arc<Shared>,
    runtime: tokio::runtime::Handle,
}

impl Usbmux {
    pub fn new(runtime: tokio::runtime::Handle) -> Usbmux {
        Usbmux {
            shared: Arc::new(Shared {
                port: Mutex::new(None),
                ports: Mutex::new(BTreeSet::new()),
                devices: Mutex::new(HashMap::new()),
                carried: AtomicU64::new(0),
            }),
            runtime,
        }
    }

    /// Connections carried so far (for the log).
    pub fn carried(&self) -> u64 {
        self.shared.carried.load(Ordering::Relaxed)
    }
}

impl Tunnel for Usbmux {
    fn tick(&self, port: Option<u16>) {
        *locked(&self.shared.port) = port;
        let found = match port {
            None => Vec::new(),
            Some(_) => match self
                .runtime
                .block_on(async { tokio::time::timeout(TIMEOUT, list()).await })
            {
                Ok(Ok(l)) => l,
                Ok(Err(e)) => {
                    tracing::warn!("{e}");
                    return;
                }
                Err(_) => {
                    tracing::warn!("Apple's USB service didn't answer");
                    return;
                }
            },
        };
        let mut g = locked(&self.shared.devices);
        g.retain(|serial, d| {
            let stays = found.iter().any(|f| f.serial == *serial && f.id == d.id);
            if !stays {
                d.task.abort();
            }
            stays
        });
        for f in found {
            if g.contains_key(&f.serial) {
                continue;
            }
            let task = self
                .runtime
                .spawn(keep_spares(self.shared.clone(), f.clone()));
            g.insert(
                f.serial,
                Device {
                    id: f.id,
                    state: TunnelState::OpenApp,
                    task,
                },
            );
        }
    }

    fn add_port(&self, port: u16) {
        locked(&self.shared.ports).insert(port);
    }

    fn remove_port(&self, port: u16) {
        locked(&self.shared.ports).remove(&port);
    }

    fn devices(&self) -> Vec<TunnelDevice> {
        let mut out: Vec<TunnelDevice> = locked(&self.shared.devices)
            .iter()
            .map(|(serial, d)| TunnelDevice {
                serial: serial.clone(),
                name: "iPhone or iPad".into(),
                state: d.state,
            })
            .collect();
        out.sort_by(|a, b| a.serial.cmp(&b.serial));
        out
    }
}

/// Runs until the device is unplugged (the task is aborted): each slot opens a
/// spare, waits for the app to use it, carries it in the background, repeats.
async fn keep_spares(shared: Arc<Shared>, device: Attached) {
    let mut slots = tokio::task::JoinSet::new();
    for _ in 0..SPARES {
        let (shared, device) = (shared.clone(), device.clone());
        slots.spawn(async move {
            // Dropping this set (unplugged) ends the carried connections too.
            let mut carried = tokio::task::JoinSet::new();
            loop {
                while carried.try_join_next().is_some() {}
                match spare(&shared, &device).await {
                    Ok((mut app, mut here)) => {
                        shared.carried.fetch_add(1, Ordering::Relaxed);
                        carried.spawn(async move {
                            // Ends when either side closes; that's not an error.
                            let _ = tokio::io::copy_bidirectional(&mut app, &mut here).await;
                        });
                    }
                    Err(why) => {
                        if let Refused::Other(e) = why {
                            tracing::debug!("USB tunnel to {}: {e}", device.serial);
                        }
                        shared.set_state(&device.serial, TunnelState::OpenApp);
                        tokio::time::sleep(RETRY).await;
                    }
                }
            }
        });
    }
    while slots.join_next().await.is_some() {}
}

async fn spare(shared: &Shared, device: &Attached) -> Result<(Box<dyn Io>, TcpStream), Refused> {
    let port = (*locked(&shared.port)).ok_or(Refused::NotOpen)?;
    let mut app = service().await.map_err(|e| Refused::Other(e.to_string()))?;
    tokio::time::timeout(TIMEOUT, connect_on(&mut app, device.id, TUNNEL_PORT))
        .await
        .map_err(|_| Refused::Other("no answer".into()))??;
    let here = wait_for_use(
        &mut app,
        port,
        |p| shared.allowed(p),
        || shared.set_state(&device.serial, TunnelState::Ready),
    )
    .await?;
    Ok((app, here))
}

/// Say hello, wait (as long as it takes) for the app to want something, and
/// open that port here.
async fn wait_for_use<S: AsyncRead + AsyncWrite + Unpin>(
    app: &mut S,
    port: u16,
    allowed: impl Fn(u16) -> bool,
    ready: impl FnOnce(),
) -> Result<TcpStream, Refused> {
    let io = |e: std::io::Error| Refused::Other(e.to_string());
    app.write_all(&tunnel_hello(port)).await.map_err(io)?;
    ready();
    let mut head = [0u8; TUNNEL_HEADER];
    app.read_exact(&mut head).await.map_err(io)?;
    let wants = parse_tunnel_open(&head)
        .filter(|p| allowed(*p))
        .ok_or_else(|| Refused::Other("asked for something that isn't DeskSpan's".into()))?;
    let here = TcpStream::connect((Ipv4Addr::LOCALHOST, wants))
        .await
        .map_err(io)?;
    here.set_nodelay(true).map_err(io)?;
    Ok(here)
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspan_protocol::frame::tunnel_open;
    use tokio::net::TcpListener;

    async fn read_request<S: AsyncRead + Unpin>(s: &mut S) -> Dictionary {
        let mut head = [0u8; 16];
        s.read_exact(&mut head).await.unwrap();
        assert_eq!(head[4..12], [1, 0, 0, 0, 8, 0, 0, 0]);
        let len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
        let mut body = vec![0u8; len - 16];
        s.read_exact(&mut body).await.unwrap();
        plist::from_bytes::<Value>(&body)
            .unwrap()
            .into_dictionary()
            .unwrap()
    }

    fn result(n: u64) -> Dictionary {
        let mut d = Dictionary::new();
        d.insert("MessageType".into(), "Result".into());
        d.insert("Number".into(), n.into());
        d
    }

    #[tokio::test]
    async fn connects_to_a_port_on_the_device() {
        let (mut us, mut service) = tokio::io::duplex(8192);
        let fake = tokio::spawn(async move {
            for n in [0, 3] {
                let r = read_request(&mut service).await;
                assert_eq!(r.get("MessageType").unwrap().as_string(), Some("Connect"));
                assert_eq!(r.get("DeviceID").unwrap().as_unsigned_integer(), Some(7));
                // 47110 = 0xB806, bytes swapped = 0x06B8.
                assert_eq!(
                    r.get("PortNumber").unwrap().as_unsigned_integer(),
                    Some(0x06B8)
                );
                service
                    .write_all(&encode(result(n)).unwrap())
                    .await
                    .unwrap();
            }
        });
        assert!(connect_on(&mut us, 7, TUNNEL_PORT).await.is_ok());
        assert!(matches!(
            connect_on(&mut us, 7, TUNNEL_PORT).await,
            Err(Refused::NotOpen)
        ));
        fake.await.unwrap();
    }

    #[test]
    fn lists_only_devices_on_a_cable() {
        let xml = br#"<?xml version="1.0"?><plist version="1.0"><dict><key>DeviceList</key><array>
          <dict><key>Properties</key><dict><key>ConnectionType</key><string>USB</string><key>DeviceID</key><integer>4</integer><key>SerialNumber</key><string>AAA</string></dict></dict>
          <dict><key>Properties</key><dict><key>ConnectionType</key><string>Network</string><key>DeviceID</key><integer>5</integer><key>SerialNumber</key><string>BBB</string></dict></dict>
        </array></dict></plist>"#;
        let d = plist::from_bytes::<Value>(xml)
            .unwrap()
            .into_dictionary()
            .unwrap();
        assert_eq!(
            attached(&d),
            vec![Attached {
                id: 4,
                serial: "AAA".into()
            }]
        );
    }

    #[tokio::test]
    async fn carries_the_apps_connection_to_deskspan_only() {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut c, _) = server.accept().await.unwrap();
            let mut b = [0u8; 4];
            c.read_exact(&mut b).await.unwrap();
            c.write_all(&b).await.unwrap();
        });
        // The app takes a spare and talks through it.
        let (mut us, mut app) = tokio::io::duplex(1024);
        let pipe = tokio::spawn(async move {
            let mut here = wait_for_use(&mut us, port, |p| p == port, || {})
                .await
                .ok()
                .unwrap();
            let _ = tokio::io::copy_bidirectional(&mut us, &mut here).await;
        });
        let mut hello = [0u8; TUNNEL_HEADER];
        app.read_exact(&mut hello).await.unwrap();
        assert_eq!(hello, tunnel_hello(port));
        app.write_all(&tunnel_open(port)).await.unwrap();
        app.write_all(b"ping").await.unwrap();
        let mut back = [0u8; 4];
        app.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"ping");
        drop(app);
        pipe.await.unwrap();

        // Any other port on the computer is refused.
        let (mut us, mut app) = tokio::io::duplex(1024);
        app.write_all(&tunnel_open(22)).await.unwrap();
        assert!(wait_for_use(&mut us, port, |p| p == port, || {})
            .await
            .is_err());
    }
}
