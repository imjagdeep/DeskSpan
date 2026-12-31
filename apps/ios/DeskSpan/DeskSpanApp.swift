import SwiftUI

@main
struct DeskSpanApp: App {
    @StateObject private var tunnel = Tunnel.shared
    @StateObject private var session = Session(tunnel: .shared)
    @StateObject private var finder = Finder()
    @StateObject private var beacon = Beacon()
    @Environment(\.scenePhase) private var scene

    var body: some Scene {
        WindowGroup {
            GeometryReader { g in
                ZStack {
                    if session.active {
                        // Under the card from the first moment, so the first picture isn't missed.
                        if session.video != nil || session.phase == .lost { ScreenPage(video: session.video) }
                        if session.phase != .live { StatusPage() }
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
            .alert("\(beacon.invite?.host ?? "A computer") wants to use this device as a screen", isPresented: Binding(get: { beacon.invite != nil }, set: { _ in })) {
                Button("Connect") { if let i = beacon.answer(true) { come(i) } }
                Button("Not now", role: .cancel) { _ = beacon.answer(false) }
            } message: {
                Text("Only connect to a computer you know.")
            }
            // Paired before and at the same address: no question.
            .onChange(of: beacon.invite) { _, i in
                if let i, !session.active, session.paired.contains(where: { $0.address == i.address }), beacon.answer(true) != nil { come(i) }
            }
            .onOpenURL { url in
                // deskspan://192.168.1.5:47800/#t=…
                let web = url.absoluteString.replacingOccurrences(of: "deskspan://", with: "http://")
                if let (address, token) = Address.parse(web) { session.connect(to: address, token: token) }
            }
            .onChange(of: scene, initial: true) {
                switch scene {
                case .active:
                    session.locate = { [weak finder] service in
                        guard let finder, let c = finder.computers.first(where: { $0.name == service }) else { return nil }
                        return await finder.resolve(c)
                    }
                    session.wake()
                    tunnel.start()
                    finder.start()
                    beacon.start()
                case .background:
                    finder.stop()
                    beacon.stop()
                    // Its connections go through here; without one, let go.
                    if session.address?.isCable != true || !session.active { tunnel.stop() }
                default: break
                }
            }
        }
    }

    private func come(_ i: Invite) {
        let known = session.paired.first { $0.address == i.address }
        session.connect(to: i.address, token: known == nil ? i.token : nil, known: known, service: i.host)
    }

    private func measure() {
        guard let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first else { return }
        let size = window.bounds.size
        session.screen = ScreenInfo(w: Int(size.width), h: Int(size.height), dpr: Double(window.screen.scale))
    }
}
