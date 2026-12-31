//! Bytes on a cable.
//!
//! * **Picture packets** on a TCP connection carry a two-byte big-endian
//!   length in front of each packet (RFC 4571), the framing WebRTC itself uses
//!   for ICE over TCP.
//! * **iPhone/iPad tunnel:** Apple's USB link only lets the computer open
//!   connections, never the device. So the computer opens a few spare ones to
//!   the app, each starting with [`tunnel_hello`]. When something in the app
//!   wants to reach the computer's port N, the app takes a spare connection and
//!   sends [`tunnel_open`]; from then on it is a plain two-way pipe to port N.

/// The app listens here for the computer's spare connections.
pub const TUNNEL_PORT: u16 = 47110;
pub const TUNNEL_HEADER: usize = 8;
const MAGIC: [u8; 4] = *b"DSPN";
const VERSION: u8 = 1;

/// A packet with its length in front. None if it's too long for the framing.
pub fn frame(packet: &[u8]) -> Option<Vec<u8>> {
    let len = u16::try_from(packet.len()).ok()?;
    let mut out = Vec::with_capacity(packet.len() + 2);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(packet);
    Some(out)
}

fn header(kind: u8, port: u16) -> [u8; TUNNEL_HEADER] {
    let p = port.to_be_bytes();
    let m = MAGIC;
    [m[0], m[1], m[2], m[3], VERSION, kind, p[0], p[1]]
}

/// Computer → app on a new spare connection; `port` is DeskSpan's own port.
pub fn tunnel_hello(port: u16) -> [u8; TUNNEL_HEADER] {
    header(0, port)
}

/// App → computer: connect this one to `port` on the computer.
pub fn tunnel_open(port: u16) -> [u8; TUNNEL_HEADER] {
    header(1, port)
}

/// The port from an app's open request, or None if it isn't one.
pub fn parse_tunnel_open(h: &[u8; TUNNEL_HEADER]) -> Option<u16> {
    let port = u16::from_be_bytes([h[6], h[7]]);
    (h[..4] == MAGIC && h[4] == VERSION && h[5] == 1 && port != 0).then_some(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn bytes_match_the_examples() {
        let f: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/messages.json")).unwrap();
        let b = &f["bytes"];
        assert_eq!(hex(&tunnel_hello(47800)), b["tunnel-hello-47800"]);
        assert_eq!(hex(&tunnel_open(47800)), b["tunnel-open-47800"]);
        assert_eq!(hex(&frame(&[1, 2, 3]).unwrap()), b["frame-010203"]);
    }

    #[test]
    fn only_a_real_open_request_counts() {
        assert_eq!(parse_tunnel_open(&tunnel_open(80)), Some(80));
        assert_eq!(parse_tunnel_open(&tunnel_hello(80)), None);
        assert_eq!(parse_tunnel_open(&tunnel_open(0)), None);
        assert_eq!(parse_tunnel_open(b"GET / HT"), None);
        assert!(frame(&vec![0; 70_000]).is_none());
    }
}
