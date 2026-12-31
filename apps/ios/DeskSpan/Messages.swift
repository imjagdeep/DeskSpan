// The messages of packages/protocol (ts/index.ts, src/lib.rs) and the bytes
// of the USB tunnel (src/frame.rs). Tested against fixtures/messages.json.

import Foundation

struct ScreenInfo: Codable, Equatable {
    var w: Int
    var h: Int
    var dpr: Double
}

enum Auth: Equatable {
    case token(String)
    case code(String)
    case device(id: String, key: String)
    /// No code: the computer asks the person there.
    case ask
}

struct Telemetry: Codable, Equatable {
    var fps: Double?
    var rtt_ms: Double?
    var delay_ms: Double?
    var kbps: Double?
    var dropped: Int?
    var lost: Int?
    var width: Int?
    var height: Int?
    var codec: String?
    var decoder: String?
}

/// To the computer.
enum Outbound {
    case hello(name: String, screen: ScreenInfo, auth: Auth)
    case answer(sdp: String)
    case ice(candidate: String, mid: String?, line: Int32)
    case screen(ScreenInfo)
    case screenStart
    case screenStop
    case stats(Telemetry)

    var json: [String: Any] {
        func info(_ s: ScreenInfo) -> [String: Any] { ["w": s.w, "h": s.h, "dpr": s.dpr] }
        switch self {
        case let .hello(name, screen, auth):
            let a: [String: Any]
            switch auth {
            case let .token(t): a = ["kind": "token", "token": t]
            case let .code(c): a = ["kind": "code", "code": c]
            case let .device(id, key): a = ["kind": "device", "id": id, "key": key]
            case .ask: a = ["kind": "ask"]
            }
            return ["t": "hello", "name": name, "screen": info(screen), "auth": a, "viewer": false]
        case let .answer(sdp):
            return ["t": "answer", "sdp": sdp]
        case let .ice(candidate, mid, line):
            return ["t": "ice", "c": ["candidate": candidate, "sdpMid": mid ?? "", "sdpMLineIndex": line]]
        case let .screen(s):
            return info(s).merging(["t": "screen"]) { a, _ in a }
        case .screenStart:
            return ["t": "screen-start"]
        case .screenStop:
            return ["t": "screen-stop"]
        case let .stats(s):
            let all: [String: Any?] = [
                "fps": s.fps, "rtt_ms": s.rtt_ms, "delay_ms": s.delay_ms, "kbps": s.kbps, "dropped": s.dropped, "lost": s.lost,
                "width": s.width, "height": s.height, "codec": s.codec, "decoder": s.decoder,
            ]
            return all.compactMapValues { $0 }.merging(["t": "stats"]) { a, _ in a }
        }
    }

    var text: String {
        // Only strings, numbers and dictionaries above: this can't fail.
        String(decoding: try! JSONSerialization.data(withJSONObject: json), as: UTF8.self)
    }
}

/// From the computer. Anything else is ignored.
enum Inbound: Equatable {
    case needCode
    case wrongCode(left: Int)
    /// Allow is showing there (`host`: what that computer calls itself).
    case wait(host: String?)
    /// `late`: nobody answered.
    case denied(late: Bool)
    case welcome(id: String, key: String?, host: String, control: Bool)
    case offer(sdp: String)
    case control(Bool)
    case notice(String)
    case bye(String)

    init?(_ text: String) {
        guard let o = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any] else { return nil }
        switch o["t"] as? String {
        case "need-code": self = .needCode
        case "wait": self = .wait(host: o["host"] as? String)
        case "denied": self = .denied(late: o["late"] as? Bool ?? false)
        case "wrong-code":
            guard let left = o["left"] as? Int else { return nil }
            self = .wrongCode(left: left)
        case "welcome":
            guard let id = o["id"] as? String, let host = o["host"] as? String, let control = o["control"] as? Bool else { return nil }
            self = .welcome(id: id, key: o["key"] as? String, host: host, control: control)
        case "offer":
            guard let sdp = o["sdp"] as? String else { return nil }
            self = .offer(sdp: sdp)
        case "control":
            guard let on = o["on"] as? Bool else { return nil }
            self = .control(on)
        case "notice":
            guard let text = o["text"] as? String else { return nil }
            self = .notice(text)
        case "bye":
            guard let reason = o["reason"] as? String else { return nil }
            self = .bye(reason)
        default: return nil
        }
    }
}

/// The USB tunnel's eight-byte headers.
enum TunnelBytes {
    static let port: UInt16 = 47110
    static let size = 8
    private static let magic: [UInt8] = Array("DSPN".utf8)

    static func open(_ port: UInt16) -> Data {
        Data(magic + [1, 1, UInt8(port >> 8), UInt8(port & 0xFF)])
    }

    /// DeskSpan's port on the computer, from its hello.
    static func parseHello(_ data: Data) -> UInt16? {
        let b = [UInt8](data)
        guard b.count == size, Array(b[0 ..< 4]) == magic, b[4] == 1, b[5] == 0 else { return nil }
        let port = UInt16(b[6]) << 8 | UInt16(b[7])
        return port == 0 ? nil : port
    }
}

/// "http://192.168.1.5:47800/#t=…", "192.168.1.5" or "mac.local:47800".
struct Address: Codable, Hashable {
    var host: String
    var port: UInt16
    static let defaultPort: UInt16 = 47800

    /// The address, and the one-time token if the link has one.
    static func parse(_ raw: String) -> (Address, token: String?)? {
        let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, let c = URLComponents(string: text.contains("://") ? text : "http://\(text)"),
              c.scheme == "http", let host = c.host, !host.isEmpty, !host.contains(" "),
              let port = UInt16(exactly: c.port ?? Int(defaultPort)), port > 0
        else { return nil }
        let token = c.fragment.flatMap { $0.hasPrefix("t=") ? String($0.dropFirst(2)) : nil }
        return (Address(host: host, port: port), token)
    }

    var text: String { "\(host):\(port)" }
    var socket: URL? { URL(string: "ws://\(host.contains(":") ? "[\(host)]" : host):\(port)/ws") }
    /// Everything on this device's loopback goes through the USB cable.
    var isCable: Bool { host == "127.0.0.1" }
}
