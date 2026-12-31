//! Phones and tablets with the DeskSpan app open: finding them and inviting
//! them, so nobody has to scan a code or type an address.
//!
//! They announce themselves over multicast DNS (discover.rs). Many routers and
//! phone hotspots drop those announcements, so when none is heard, the
//! addresses of the network this computer is on are tried one by one. Only
//! small private networks, and only while someone looks at the list.

use crate::discover::{self, Found};
use crate::server::{self, Hub};
use deskspan_protocol::{Nearby, NearbyAnswer, NEARBY_PORT};
use futures_util::StreamExt;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

const LISTEN: Duration = Duration::from_millis(1500);
/// A device on the same network answers well within this.
const TRY: Duration = Duration::from_millis(600);
/// How long someone has to tap Connect on the device.
const ANSWER: Duration = Duration::from_secs(60);
/// The list asks every few seconds; the whole network is tried this often.
const SWEEP_EVERY: Duration = Duration::from_secs(20);
/// The largest network tried address by address (a /24).
const MAX_HOSTS: u32 = 254;
/// The longest answer read from a device.
const MAX_LINE: u64 = 4096;

pub async fn find() -> Result<Vec<Found>, String> {
    let heard = tauri::async_runtime::spawn_blocking(|| discover::find_screens(LISTEN))
        .await
        .map_err(|e| format!("the search stopped: {e}"))?;
    match heard {
        Ok(list) if !list.is_empty() => Ok(list),
        other => {
            let tried = sweep().await;
            // Without announcements this may still find them.
            if tried.is_empty() {
                other
            } else {
                Ok(tried)
            }
        }
    }
}

/// Every other address of a small private network.
fn neighbours(own: Ipv4Addr, mask: Ipv4Addr) -> Vec<Ipv4Addr> {
    let (own, mask) = (u32::from(own), u32::from(mask));
    let hosts = (!mask).saturating_sub(1);
    let ip = Ipv4Addr::from(own);
    if hosts == 0 || hosts > MAX_HOSTS || !server::is_private_lan(ip) || ip.is_link_local() {
        return Vec::new();
    }
    let net = own & mask;
    (1..=hosts)
        .map(|n| net + n)
        .filter(|a| *a != own)
        .map(Ipv4Addr::from)
        .collect()
}

/// When the network was last tried, and who answered.
static LAST: Mutex<Option<(Instant, Vec<Ipv4Addr>)>> = Mutex::new(None);

fn last() -> MutexGuard<'static, Option<(Instant, Vec<Ipv4Addr>)>> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn sweep() -> Vec<Found> {
    let known = last()
        .as_ref()
        .filter(|(at, _)| at.elapsed() < SWEEP_EVERY)
        .map(|(_, ips)| ips.clone());
    // In between, only the ones that answered: are they still there?
    if let Some(ips) = known {
        return ask_all(ips).await;
    }
    let mut all: Vec<Ipv4Addr> = discover::own_networks()
        .into_iter()
        .flat_map(|(ip, mask)| neighbours(ip, mask))
        .collect();
    all.sort_unstable();
    all.dedup();
    let found = ask_all(all).await;
    let ips = found
        .iter()
        .filter_map(|f| f.address.parse::<SocketAddrV4>().ok())
        .map(|a| *a.ip())
        .collect();
    *last() = Some((Instant::now(), ips));
    found
}

async fn ask_all(all: Vec<Ipv4Addr>) -> Vec<Found> {
    let mut found: Vec<Found> = futures_util::stream::iter(all)
        .map(who)
        .buffer_unordered(64)
        .filter_map(|f| async { f })
        .collect()
        .await;
    found.sort_by_key(|f| f.name.to_lowercase());
    found
}

async fn who(ip: Ipv4Addr) -> Option<Found> {
    let at = SocketAddrV4::new(ip, NEARBY_PORT);
    let s = timeout(TRY, TcpStream::connect(at)).await.ok()?.ok()?;
    match exchange(s, &Nearby::Who, TRY).await {
        Ok(NearbyAnswer::Screen { name, kind }) => Some(Found {
            name: crate::devices::clean_name(&name),
            address: at.to_string(),
            addresses: vec![at.to_string()],
            kind: Some(kind),
        }),
        _ => None,
    }
}

/// One line there, one line back.
async fn exchange(
    mut s: TcpStream,
    ask: &Nearby<'_>,
    wait: Duration,
) -> Result<NearbyAnswer, String> {
    let mut line = serde_json::to_string(ask).map_err(|e| e.to_string())?;
    line.push('\n');
    s.write_all(line.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let mut answer = String::new();
    timeout(
        wait,
        BufReader::new(s.take(MAX_LINE)).read_line(&mut answer),
    )
    .await
    .map_err(|_| "no answer".to_string())?
    .map_err(|e| e.to_string())?;
    serde_json::from_str(&answer).map_err(|e| e.to_string())
}

/// Ask a device to come and be a screen. Ends when someone there answered;
/// it then connects by itself.
pub async fn invite(
    hub: &Arc<Hub>,
    name: &str,
    address: &str,
    control: bool,
) -> Result<(), String> {
    let at: SocketAddr = address
        .parse()
        .map_err(|_| format!("\"{address}\" isn't a device's address"))?;
    let SocketAddr::V4(v4) = at else {
        return Err("that device has no address DeskSpan can use".into());
    };
    if !server::is_private_lan(*v4.ip()) {
        return Err("DeskSpan only invites devices on your own network".into());
    }
    let s = match timeout(Duration::from_secs(5), TcpStream::connect(at)).await {
        Ok(Ok(s)) => s,
        _ => {
            return Err(format!(
                "{name} didn't answer. Open DeskSpan there and try again."
            ))
        }
    };
    let (port, token) = hub.invite(at.ip(), control)?;
    let host = discover::display_name();
    let ask = Nearby::Invite {
        host: &host,
        port,
        token: &token,
    };
    match exchange(s, &ask, ANSWER).await {
        Ok(NearbyAnswer::Coming) => Ok(()),
        Ok(NearbyAnswer::No) => {
            hub.withdraw_invite(&token);
            Err(format!("{name} said not now"))
        }
        Ok(NearbyAnswer::Screen { .. }) | Err(_) => {
            hub.withdraw_invite(&token);
            Err(format!("nobody answered on {name}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }

    #[test]
    fn tries_only_small_private_networks() {
        // An iPhone's hotspot: 172.20.10.0/28.
        let hotspot = neighbours(ip("172.20.10.4"), ip("255.255.255.240"));
        assert_eq!(hotspot.len(), 13);
        assert!(hotspot.contains(&ip("172.20.10.1")));
        assert!(!hotspot.contains(&ip("172.20.10.4")));
        assert_eq!(
            neighbours(ip("192.168.1.9"), ip("255.255.255.0")).len(),
            253
        );
        for (a, m) in [
            ("10.0.0.5", "255.0.0.0"),
            ("8.8.8.8", "255.255.255.0"),
            ("100.81.109.18", "255.255.255.255"),
            ("169.254.3.4", "255.255.255.0"),
            ("192.168.1.9", "255.255.255.255"),
        ] {
            assert!(neighbours(ip(a), ip(m)).is_empty(), "{a}/{m}");
        }
    }

    #[tokio::test]
    async fn asks_a_device_who_it_is() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = l.local_addr().unwrap();
        let device = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut s = BufReader::new(s);
            let mut line = String::new();
            s.read_line(&mut line).await.unwrap();
            s.get_mut()
                .write_all(b"{\"t\":\"screen\",\"name\":\"iPad\",\"kind\":\"ipad\"}\n")
                .await
                .unwrap();
            line
        });
        let s = TcpStream::connect(at).await.unwrap();
        let a = exchange(s, &Nearby::Who, TRY).await.unwrap();
        assert_eq!(
            a,
            NearbyAnswer::Screen {
                name: "iPad".into(),
                kind: "ipad".into()
            }
        );
        assert_eq!(device.await.unwrap(), "{\"t\":\"who\"}\n");
    }
}
