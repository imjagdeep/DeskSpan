//! This computer as a screen for another one: it can be found and invited
//! like a phone or tablet with the DeskSpan app open (nearby.rs is the other
//! side). Someone here has to say yes; then its screen opens in a window.

use crate::discover;
use crate::server::is_private_lan;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::timeout;

/// A question has to come this soon after connecting.
const ASK: Duration = Duration::from_secs(5);
/// Shorter than the other computer waits, so both sides give up together.
const ANSWER: Duration = Duration::from_secs(55);
/// After a no, that computer can't ask again for this long.
const QUIET: Duration = Duration::from_secs(30);
const MAX_LINE: u64 = 4096;

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
enum Ask {
    Who,
    Invite {
        host: String,
        port: u16,
        token: String,
    },
}

/// The question on this computer's screen.
#[derive(Debug, Clone, Serialize)]
pub struct Invited {
    pub id: u64,
    pub host: String,
}

struct Open {
    view: Invited,
    answer: oneshot::Sender<bool>,
}

#[derive(Default)]
struct Inner {
    next: u64,
    open: Option<Open>,
    refused: Option<(IpAddr, Instant)>,
}

#[derive(Default)]
pub struct Beacon(Mutex<Inner>);

impl Beacon {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn invited(&self) -> Option<Invited> {
        self.lock().open.as_ref().map(|o| o.view.clone())
    }

    pub fn answer(&self, id: u64, yes: bool) {
        let mut g = self.lock();
        if g.open.as_ref().is_some_and(|o| o.view.id == id) {
            if let Some(o) = g.open.take() {
                let _ = o.answer.send(yes);
            }
        }
    }

    /// One question at a time; None: not now.
    fn ask(&self, host: &str, from: IpAddr) -> Option<(u64, oneshot::Receiver<bool>)> {
        let mut g = self.lock();
        let quiet = g
            .refused
            .is_some_and(|(ip, at)| ip == from && at.elapsed() < QUIET);
        if g.open.is_some() || quiet {
            return None;
        }
        g.next += 1;
        let (tx, rx) = oneshot::channel();
        let id = g.next;
        g.open = Some(Open {
            view: Invited {
                id,
                host: crate::devices::clean_name(host),
            },
            answer: tx,
        });
        Some((id, rx))
    }

    fn done(&self, id: u64) {
        let mut g = self.lock();
        if g.open.as_ref().is_some_and(|o| o.view.id == id) {
            g.open = None;
        }
    }
}

/// Listen for as long as DeskSpan is open. Failing only means other
/// computers can't invite this one.
pub fn start(app: AppHandle) {
    app.manage(Beacon::default());
    tauri::async_runtime::spawn(async move {
        let port = deskspan_protocol::NEARBY_PORT;
        let listener = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("other computers can't invite this one (port {port}): {e}");
                return;
            }
        };
        let _ = tauri::async_runtime::spawn_blocking(discover::announce_screen).await;
        loop {
            match listener.accept().await {
                Ok((s, from)) => {
                    let near = matches!(from.ip(), IpAddr::V4(ip) if is_private_lan(ip) || ip.is_loopback());
                    if near {
                        tauri::async_runtime::spawn(serve(app.clone(), s, from.ip()));
                    }
                }
                Err(e) => {
                    tracing::warn!("invitations: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });
}

async fn serve(app: AppHandle, mut s: TcpStream, from: IpAddr) {
    let mut line = String::new();
    let (read, mut write) = s.split();
    let mut read = BufReader::new(read.take(MAX_LINE));
    match timeout(ASK, read.read_line(&mut line)).await {
        Ok(Ok(n)) if n > 0 => {}
        _ => return,
    }
    let Ok(ask) = serde_json::from_str::<Ask>(&line) else {
        return;
    };
    let (host, port, token) = match ask {
        Ask::Who => {
            let me = serde_json::json!({ "t": "screen", "name": discover::display_name(), "kind": "computer" });
            let _ = write.write_all(format!("{me}\n").as_bytes()).await;
            return;
        }
        Ask::Invite { host, port, token } => (host, port, token),
    };
    let ok = !token.is_empty() && token.bytes().all(|b| b.is_ascii_hexdigit());
    let beacon = app.state::<Beacon>();
    let asked = if ok { beacon.ask(&host, from) } else { None };
    let Some((id, answer)) = asked else {
        let _ = write.write_all(b"{\"t\":\"no\"}\n").await;
        return;
    };
    let changed = || {
        if let Err(e) = app.emit("hub-changed", ()) {
            tracing::warn!("cannot update the window: {e}");
        }
    };
    changed();
    crate::tray::show_main(&app);
    let mut rest = String::new();
    let yes = tokio::select! {
        a = timeout(ANSWER, answer) => matches!(a, Ok(Ok(true))),
        // The other computer gave up: the question goes away.
        _ = read.read_line(&mut rest) => {
            beacon.done(id);
            changed();
            return;
        }
    };
    beacon.done(id);
    changed();
    if !yes {
        beacon.lock().refused = Some((from, Instant::now()));
        let _ = write.write_all(b"{\"t\":\"no\"}\n").await;
        return;
    }
    if let Err(e) = write.write_all(b"{\"t\":\"coming\"}\n").await {
        tracing::warn!("cannot answer {host}: {e}");
        return;
    }
    if let Err(e) = crate::show_viewer(&app, &host, &format!("{from}:{port}"), Some(&token)) {
        crate::notify(&app, "DeskSpan couldn't open the screen", &e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_question_at_a_time_and_quiet_after_a_no() {
        let b = Beacon::default();
        let (a, c): (IpAddr, IpAddr) = (
            "192.168.1.5".parse().unwrap(),
            "192.168.1.6".parse().unwrap(),
        );
        let (id, mut rx) = b.ask("Mini PC\n", a).unwrap();
        assert_eq!(b.invited().unwrap().host, "Mini PC");
        assert!(b.ask("Other", c).is_none());
        // An answer to an older question changes nothing.
        b.answer(id + 1, true);
        assert!(rx.try_recv().is_err());
        b.answer(id, true);
        assert!(rx.try_recv().unwrap());
        assert!(b.invited().is_none());
        b.lock().refused = Some((a, Instant::now()));
        assert!(b.ask("Mini PC", a).is_none());
        assert!(b.ask("Other", c).is_some());
    }

    #[test]
    fn reads_what_the_other_computer_sends() {
        let sent = serde_json::to_string(&deskspan_protocol::Nearby::Invite {
            host: "Studio Mac",
            port: 47800,
            token: "00ff",
        })
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Ask>(&sent).unwrap(),
            Ask::Invite {
                host: "Studio Mac".into(),
                port: 47800,
                token: "00ff".into()
            }
        );
        assert_eq!(
            serde_json::from_str::<Ask>("{\"t\":\"who\"}").unwrap(),
            Ask::Who
        );
    }
}
