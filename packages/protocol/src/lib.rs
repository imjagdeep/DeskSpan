//! What a DeskSpan computer (the host) and a screen (a browser, the Android
//! app or the iPhone/iPad app) say to each other.
//!
//! JSON text over a WebSocket at `/ws` pairs the device and sets up WebRTC;
//! picture, sound and input then travel over WebRTC. `ts/index.ts` is the same
//! thing in TypeScript, and `fixtures/messages.json` holds an example of every
//! message: the Rust, TypeScript, Kotlin and Swift tests all read that file, so
//! a change that breaks one client fails its tests.

pub mod frame;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScreenInfo {
    /// CSS pixels (points on iOS, dp on Android)
    pub w: u32,
    pub h: u32,
    /// device pixels per CSS pixel
    pub dpr: f64,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Auth {
    /// The one-time link in the QR code.
    Token { token: String },
    /// The six digits.
    Code { code: String },
    /// A device that was allowed before.
    Device { id: String, key: String },
    /// From another computer's DeskSpan window (Connect): no code, the
    /// user here just answers Allow or Don't allow.
    Ask,
}

/// How the picture is doing, measured on the screen once a second. A figure
/// the device can't measure is left out, never guessed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Telemetry {
    pub fps: Option<f64>,
    /// Network round trip.
    pub rtt_ms: Option<f64>,
    /// Half the round trip + waiting in the buffer + decoding. Capture and
    /// encoding on the computer are not in it.
    pub delay_ms: Option<f64>,
    pub kbps: Option<f64>,
    /// Pictures thrown away since the picture started.
    pub dropped: Option<u64>,
    /// Network packets lost since the picture started.
    pub lost: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// "H264"
    pub codec: Option<String>,
    /// What decodes it, e.g. "VideoToolbox".
    pub decoder: Option<String>,
}

impl Telemetry {
    /// Comes from another device: drop nonsense and shorten the texts.
    pub fn tidy(mut self) -> Telemetry {
        for v in [
            &mut self.fps,
            &mut self.rtt_ms,
            &mut self.delay_ms,
            &mut self.kbps,
        ] {
            *v = v.filter(|n| n.is_finite() && (0.0..=10_000_000.0).contains(n));
        }
        for t in [&mut self.codec, &mut self.decoder] {
            *t = t.take().map(|s| {
                s.chars()
                    .filter(|c| !c.is_control())
                    .take(40)
                    .collect::<String>()
            });
        }
        self
    }
}

/// From a screen to the computer.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum Inbound {
    Hello {
        name: String,
        screen: Option<ScreenInfo>,
        auth: Auth,
        /// Another computer's DeskSpan window: starts as a mirror.
        #[serde(default)]
        viewer: bool,
    },
    Answer {
        sdp: String,
    },
    Ice {
        c: serde_json::Value,
    },
    Screen {
        w: u32,
        h: u32,
        dpr: f64,
    },
    /// "Use as screen" tapped: start the picture (and an extend display).
    ScreenStart,
    /// Back to the screen's home page: stop the picture.
    ScreenStop,
    /// Files were sent with /api/send; one notification for the batch.
    Sent {
        count: u32,
    },
    /// Once a second while the picture is on.
    Stats(Telemetry),
}

/// From the computer to a screen. (Its ICE candidates travel in the offer.)
#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum Outbound<'a> {
    /// The link or saved key didn't work: ask for the code.
    NeedCode,
    WrongCode {
        left: u32,
    },
    /// Waiting for the user's OK on the computer.
    Wait {
        /// This computer's name, for "Waiting for <name>".
        host: &'a str,
    },
    Denied {
        /// Nobody answered in time, rather than a no.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        late: bool,
    },
    Welcome {
        id: &'a str,
        /// Only for a newly allowed device: keep it to reconnect.
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<&'a str>,
        host: &'a str,
        control: bool,
    },
    Offer {
        sdp: &'a str,
    },
    /// Control was turned on or off for this device on the computer.
    Control {
        on: bool,
    },
    /// Something the screen should show (e.g. why there's no picture).
    Notice {
        text: &'a str,
    },
    Bye {
        reason: &'a str,
    },
}

/// The screen apps listen here while they are open, so a computer can find
/// them (`_deskspan-screen._tcp`, or by trying the addresses of a small
/// network) and invite them. One JSON line each way.
pub const NEARBY_PORT: u16 = 47111;

/// From a computer to a screen app nearby.
#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum Nearby<'a> {
    /// Are you a DeskSpan screen?
    Who,
    /// Come and be a screen: connect to `port` here with this one-time token.
    Invite {
        host: &'a str,
        port: u16,
        token: &'a str,
    },
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum NearbyAnswer {
    Screen {
        name: String,
        /// "ipad", "iphone" or "android"
        kind: String,
    },
    /// The person said yes; it connects now.
    Coming,
    No,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn fixtures() -> Value {
        serde_json::from_str(include_str!("../fixtures/messages.json")).unwrap()
    }

    #[test]
    fn understands_every_message_a_screen_sends() {
        let f = fixtures();
        let list = f["toComputer"].as_object().unwrap();
        for (name, msg) in list {
            serde_json::from_value::<Inbound>(msg.clone())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let hello: Inbound = serde_json::from_value(list["hello-code"].clone()).unwrap();
        assert_eq!(
            hello,
            Inbound::Hello {
                name: "Kitchen iPad".into(),
                screen: Some(ScreenInfo {
                    w: 1180,
                    h: 820,
                    dpr: 2.0
                }),
                auth: Auth::Code {
                    code: "042137".into()
                },
                viewer: false,
            }
        );
    }

    #[test]
    fn sends_exactly_what_the_clients_are_tested_on() {
        let f = fixtures();
        let sent = [
            ("need-code", Outbound::NeedCode),
            ("wrong-code", Outbound::WrongCode { left: 3 }),
            ("wait", Outbound::Wait { host: "Studio Mac" }),
            ("denied", Outbound::Denied { late: false }),
            ("denied-late", Outbound::Denied { late: true }),
            (
                "welcome-new",
                Outbound::Welcome {
                    id: "a1b2c3d4",
                    key: Some("0f1e2d3c"),
                    host: "Studio Mac",
                    control: true,
                },
            ),
            (
                "welcome-back",
                Outbound::Welcome {
                    id: "a1b2c3d4",
                    key: None,
                    host: "Studio Mac",
                    control: false,
                },
            ),
            ("offer", Outbound::Offer { sdp: "v=0\r\n" }),
            ("control", Outbound::Control { on: true }),
            (
                "notice",
                Outbound::Notice {
                    text: "Showing a copy of the main screen",
                },
            ),
            (
                "bye",
                Outbound::Bye {
                    reason: "Sharing was turned off on the computer.",
                },
            ),
        ];
        let want = f["toScreen"].as_object().unwrap();
        assert_eq!(sent.len(), want.len(), "every message has an example");
        for (name, msg) in sent {
            assert_eq!(serde_json::to_value(&msg).unwrap(), want[name], "{name}");
        }
    }

    #[test]
    fn finds_and_invites_screens() {
        let f = fixtures();
        let invite = Nearby::Invite {
            host: "Studio Mac",
            port: 47800,
            token: "00112233445566778899aabbccddeeff",
        };
        assert_eq!(
            serde_json::to_value(Nearby::Who).unwrap(),
            f["nearby"]["who"]
        );
        assert_eq!(serde_json::to_value(invite).unwrap(), f["nearby"]["invite"]);
        let read =
            |n: &str| serde_json::from_value::<NearbyAnswer>(f["nearbyAnswer"][n].clone()).unwrap();
        assert_eq!(
            read("screen"),
            NearbyAnswer::Screen {
                name: "Kitchen iPad".into(),
                kind: "ipad".into()
            }
        );
        assert_eq!(read("coming"), NearbyAnswer::Coming);
        assert_eq!(read("no"), NearbyAnswer::No);
    }

    #[test]
    fn telemetry_from_a_device_is_tidied() {
        let t: Telemetry = serde_json::from_value(
            json!({"fps": -4.0, "rtt_ms": 3.5, "decoder": "x\n".repeat(90)}),
        )
        .unwrap();
        let t = t.tidy();
        assert_eq!(t.fps, None);
        assert_eq!(t.rtt_ms, Some(3.5));
        assert_eq!(t.decoder.unwrap().len(), 40);
    }
}
