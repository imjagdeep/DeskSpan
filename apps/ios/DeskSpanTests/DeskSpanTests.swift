import XCTest
@testable import DeskSpan

final class DeskSpanTests: XCTestCase {
    private func examples() throws -> [String: Any] {
        let url = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "messages", withExtension: "json"))
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
    }

    func testUnderstandsEveryMessageFromTheComputer() throws {
        let all = try XCTUnwrap(examples()["toScreen"] as? [String: Any])
        for (name, m) in all {
            let text = String(decoding: try JSONSerialization.data(withJSONObject: m), as: UTF8.self)
            XCTAssertNotNil(Inbound(text), name)
        }
        XCTAssertEqual(Inbound(#"{"t":"welcome","id":"a","host":"pc","control":true}"#), .welcome(id: "a", key: nil, host: "pc", control: true))
        XCTAssertNil(Inbound(#"{"t":"format-disk"}"#))
        XCTAssertNil(Inbound("not json"))
    }

    func testSendsWhatTheComputerIsTestedOn() throws {
        let all = try XCTUnwrap(examples()["toComputer"] as? [String: Any])
        let pad = ScreenInfo(w: 1180, h: 820, dpr: 2)
        let sent: [String: Outbound] = [
            "hello-code": .hello(name: "Kitchen iPad", screen: pad, auth: .code("042137")),
            "hello-device": .hello(name: "Kitchen iPad", screen: pad, auth: .device(id: "a1b2c3d4", key: "0f1e2d3c")),
            "answer": .answer(sdp: "v=0\r\n"),
            "ice": .ice(candidate: "candidate:1 1 udp 1 192.168.1.20 50000 typ host", mid: "0", line: 0),
            "screen": .screen(ScreenInfo(w: 820, h: 1180, dpr: 2)),
            "screen-start": .screenStart,
            "screen-stop": .screenStop,
            "stats": .stats(Telemetry(fps: 59.9, rtt_ms: 2.4, delay_ms: 11.8, kbps: 9200, dropped: 3, lost: 0, width: 2360, height: 1640, codec: "H264", decoder: "VideoToolbox")),
            "stats-partial": .stats(Telemetry(fps: 30)),
        ]
        for (name, m) in sent { XCTAssertEqual(m.json as NSDictionary, all[name] as? NSDictionary, name) }
    }

    func testTunnelBytes() throws {
        let all = try XCTUnwrap(examples()["bytes"] as? [String: String])
        XCTAssertEqual(TunnelBytes.open(47800).map { String(format: "%02x", $0) }.joined(), all["tunnel-open-47800"])
        let hello = try XCTUnwrap(all["tunnel-hello-47800"])
        let bytes = stride(from: 0, to: 16, by: 2).map { UInt8(hello.dropFirst($0).prefix(2), radix: 16)! }
        XCTAssertEqual(TunnelBytes.parseHello(Data(bytes)), 47800)
        XCTAssertNil(TunnelBytes.parseHello(TunnelBytes.open(47800)))
    }

    func testAddresses() {
        XCTAssertEqual(Address.parse(" http://192.168.1.5:47801/#t=00ff ")?.0, Address(host: "192.168.1.5", port: 47801))
        XCTAssertEqual(Address.parse("http://192.168.1.5:47801/#t=00ff")?.token, "00ff")
        XCTAssertEqual(Address.parse("mac.local")?.0, Address(host: "mac.local", port: 47800))
        for bad in ["", "two words", "https://example.com", "1.2.3.4:99999"] { XCTAssertNil(Address.parse(bad), bad) }
    }

    @MainActor func testSpotsOnALetterboxedPicture() {
        let box = CGRect(x: 0, y: 0, width: 1000, height: 1000), wide = CGSize(width: 1920, height: 1080)
        XCTAssertEqual(InputView.spot(CGPoint(x: 500, y: 500), in: box, picture: wide).point, CGPoint(x: 0.5, y: 0.5))
        XCTAssertFalse(InputView.spot(CGPoint(x: 500, y: 10), in: box, picture: wide).inside)
        XCTAssertFalse(InputView.spot(.zero, in: box, picture: .zero).inside)
    }

    func testKeysAndTheCablePort() {
        XCTAssertEqual([4, 29, 30, 39, 58, 227].map(KeyCodes.code), ["KeyA", "KeyZ", "Digit1", "Digit0", "F1", "MetaLeft"])
        XCTAssertNil(KeyCodes.code(200))
        XCTAssertEqual(Session.tcpPort(in: "a=mid:0\r\na=candidate:1 1 tcp 99 127.0.0.1 51234 typ host tcptype passive\r\n"), 51234)
        XCTAssertNil(Session.tcpPort(in: "a=candidate:1 1 udp 99 192.168.1.5 51234 typ host\r\n"))
    }
}
