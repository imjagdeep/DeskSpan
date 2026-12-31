import SwiftUI

@main
struct DeskSpanApp: App {
    @StateObject private var tunnel: Tunnel
    @StateObject private var session: Session
    @StateObject private var finder = Finder()
    @Environment(\.scenePhase) private var scene

    init() {
        let t = Tunnel()
        _tunnel = StateObject(wrappedValue: t)
        _session = StateObject(wrappedValue: Session(tunnel: t))
    }

    var body: some Scene {
        WindowGroup {
            GeometryReader { g in
                Group {
                    if session.phase == .live, let video = session.video {
                        ScreenPage(video: video)
                    } else if session.active {
                        StatusPage()
                    } else {
                        HomePage()
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                // The whole screen, not just the safe area: that's what an
                // extra display fills.
                .onChange(of: g.size, initial: true) { measure() }
            }
            .background(Theme.bg.ignoresSafeArea())
            .environmentObject(session)
            .environmentObject(tunnel)
            .environmentObject(finder)
            .onOpenURL { url in
                // deskspan://192.168.1.5:47800/#t=…
                let web = url.absoluteString.replacingOccurrences(of: "deskspan://", with: "http://")
                if let (address, token) = Address.parse(web) { session.connect(to: address, token: token) }
            }
            .onChange(of: scene, initial: true) {
                switch scene {
                case .active:
                    tunnel.start()
                    finder.start()
                case .background:
                    finder.stop()
                    // Its connections go through here; without one, let go.
                    if session.address?.isCable != true || !session.active { tunnel.stop() }
                default: break
                }
            }
        }
    }

    private func measure() {
        guard let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first else { return }
        let size = window.bounds.size
        session.screen = ScreenInfo(w: Int(size.width), h: Int(size.height), dpr: Double(window.screen.scale))
    }
}
