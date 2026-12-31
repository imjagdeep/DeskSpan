import SwiftUI
import XCTest
@testable import DeskSpan

/// A whole session with a real computer. Skipped unless it is told where:
/// TEST_RUNNER_DESKSPAN_LIVE="192.168.1.5:47800 <device id> <device key>"
final class LiveTests: XCTestCase {
    @MainActor func testShowsAComputersScreen() async throws {
        guard let words = ProcessInfo.processInfo.environment["DESKSPAN_LIVE"]?.split(separator: " ").map(String.init), words.count == 3 else {
            throw XCTSkip("DESKSPAN_LIVE isn't set")
        }
        let tunnel = Tunnel.shared
        let session = Session(tunnel: tunnel)
        tunnel.start()
        defer { session.leave() }
        let (address, _) = try XCTUnwrap(Address.parse(words[0]))
        if address.isCable {
            try await until("the cable") { tunnel.computerPort == address.port }
        }
        session.connect(to: address, known: Paired(id: words[1], key: words[2], host: "Test", address: address))
        try await until("a picture") { session.phase == .live }

        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        window.windowLevel = .alert
        window.rootViewController = UIHostingController(rootView: Whole().environmentObject(session))
        window.makeKeyAndVisible()
        // Figures come once a second; the second set has a bitrate.
        try await until("moving pictures") { (session.stats.fps ?? 0) > 5 && session.stats.kbps != nil }
        try await Task.sleep(for: .seconds(6))
        print("LIVE", session.stats)
        XCTAssertGreaterThan(session.stats.width ?? 0, 0)

        // The other end goes away for a moment (only a stand-in does that).
        guard ProcessInfo.processInfo.environment["DESKSPAN_DROPS"] != nil else { return }
        try await until("the drop") { session.phase == .lost }
        try await Task.sleep(for: .seconds(3))
        try await until("the picture again") { session.phase == .live }
        try await until("moving pictures again") { (session.stats.fps ?? 0) > 5 }
    }

    private struct Whole: View {
        @EnvironmentObject var session: Session
        var body: some View {
            ZStack {
                if session.video != nil || session.phase == .lost { ScreenPage(video: session.video) }
                if session.phase != .live { StatusPage() }
            }
        }
    }

    @MainActor private func until(_ what: String, _ ready: () -> Bool) async throws {
        for _ in 0 ..< 200 {
            if ready() { return }
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTFail("No \(what) after 20 seconds")
        throw CancellationError()
    }
}
