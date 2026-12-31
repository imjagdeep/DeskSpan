import Network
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
        XCTAssertEqual(Inbound(#"{"t":"wait","host":"Studio Mac"}"#), .wait(host: "Studio Mac"))
        // A computer with an older DeskSpan doesn't say who it is.
        XCTAssertEqual(Inbound(#"{"t":"wait"}"#), .wait(host: nil))
        XCTAssertEqual(Inbound(#"{"t":"denied"}"#), .denied(late: false))
        XCTAssertEqual(Inbound(#"{"t":"denied","late":true}"#), .denied(late: true))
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

    func testAsksWithoutACode() {
        XCTAssertEqual(Outbound.hello(name: "a", screen: ScreenInfo(w: 1, h: 1, dpr: 1), auth: .ask).json["auth"] as? NSDictionary, ["kind": "ask"])
    }

    func testComputersFindAndInvite() throws {
        let all = try examples(), asks = try XCTUnwrap(all["nearby"] as? [String: Any]), answers = try XCTUnwrap(all["nearbyAnswer"] as? [String: Any])
        let read = { (n: String) in BeaconMessage(try JSONSerialization.data(withJSONObject: XCTUnwrap(asks[n]))) }
        XCTAssertEqual(try read("who"), .who)
        XCTAssertEqual(try read("invite"), .invite(host: "Studio Mac", port: 47800, token: "00112233445566778899aabbccddeeff"))
        XCTAssertNil(BeaconMessage(Data(#"{"t":"invite","host":"x","port":99999,"token":"a"}"#.utf8)))
        XCTAssertEqual(BeaconMessage.screen(name: "Kitchen iPad", kind: "ipad") as NSDictionary, answers["screen"] as? NSDictionary)
        XCTAssertEqual(BeaconMessage.coming as NSDictionary, answers["coming"] as? NSDictionary)
        XCTAssertEqual(BeaconMessage.no as NSDictionary, answers["no"] as? NSDictionary)
        XCTAssertEqual(Beacon.nearby("192.168.1.5"), "192.168.1.5")
        XCTAssertEqual(Beacon.nearby("::ffff:172.20.10.2"), "172.20.10.2")
        for far in ["8.8.8.8", "100.81.109.18", "fe80::1"] { XCTAssertNil(Beacon.nearby(NWEndpoint.Host(far)), far) }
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

    @MainActor func testEveryCardHasAWayOut() {
        let all: [Session.Phase] = [.connecting, .code(message: nil), .waiting, .starting(note: nil), .lost]
            + [.denied, .late, .unreachable, .address, .noPicture(nil), .bye("Stopped there.")].map(Session.Phase.ended)
        for p in all {
            let n = Notice(p, host: "Studio Mac")
            XCTAssertFalse(n.title.isEmpty, "\(p)")
            XCTAssertFalse(n.close.isEmpty, "\(p)")
        }
        XCTAssertEqual(Notice(.waiting, host: "Studio Mac").title, "Waiting for Studio Mac…")
        XCTAssertEqual(Notice(.ended(.denied), host: "Studio Mac").go, "Try Again")
        XCTAssertEqual(Notice(.lost, host: "Studio Mac").go, "Reconnect")
    }

    /// Nobody answers on this port: it must end by itself, with a way to retry.
    @MainActor func testAnUnreachableComputerEnds() async throws {
        let s = Session(tunnel: .shared)
        s.connect(to: Address(host: "192.0.2.1", port: 47800))
        XCTAssertEqual(s.phase, .connecting)
        for _ in 0 ..< 150 where s.phase == .connecting { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertEqual(s.phase, .ended(.unreachable))
    }

    func testCallsItSlowOnlyWhenItCanBeNoticed() {
        XCTAssertFalse(Session.lagging(Telemetry(rtt_ms: 5, delay_ms: 49)))
        XCTAssertTrue(Session.lagging(Telemetry(rtt_ms: 120, delay_ms: 60)))
        XCTAssertFalse(Session.lagging(Telemetry()))
    }
}
