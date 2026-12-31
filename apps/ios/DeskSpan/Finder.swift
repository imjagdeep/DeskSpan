// DeskSpan computers sharing on this network (Bonjour, "_deskspan._tcp").

import Foundation
import Network

@MainActor
final class Finder: ObservableObject {
    struct Computer: Identifiable, Hashable {
        let name: String
        let endpoint: NWEndpoint
        var id: String { name }
        /// Without the " (2)" the network adds when a name was still in use.
        var shown: String { name.replacing(/\ \(\d+\)$/, with: "") }
    }

    @Published private(set) var computers: [Computer] = []
    /// Set when iOS keeps us off the local network.
    @Published private(set) var blocked = false
    private var browser: NWBrowser?

    func start() {
        guard browser == nil else { return }
        let b = NWBrowser(for: .bonjour(type: "_deskspan._tcp", domain: nil), using: .tcp)
        b.browseResultsChangedHandler = { [weak self] results, _ in
            let found = results.compactMap { r -> Computer? in
                guard case let .service(name, _, _, _) = r.endpoint else { return nil }
                return Computer(name: name, endpoint: r.endpoint)
            }.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
            Task { @MainActor in self?.computers = found }
        }
        b.stateUpdateHandler = { [weak self] state in
            let denied: Bool
            if case .waiting = state { denied = true } else { denied = false }
            Task { @MainActor in self?.blocked = denied }
        }
        b.start(queue: .main)
        browser = b
    }

    func stop() {
        browser?.cancel()
        browser = nil
        computers = []
    }

    /// Where a found computer is: connect once and look at where that went.
    func resolve(_ computer: Computer) async -> Address? {
        let p = NWParameters.tcp
        if let ip = p.defaultProtocolStack.internetProtocol as? NWProtocolIP.Options { ip.version = .v4 }
        let c = NWConnection(to: computer.endpoint, using: p)
        defer { c.cancel() }
        return await withCheckedContinuation { k in
            var told = false
            let tell = { (a: Address?) in
                if !told { told = true; k.resume(returning: a) }
            }
            c.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    guard case let .hostPort(host, port)? = c.currentPath?.remoteEndpoint else { return tell(nil) }
                    // "192.168.1.5%en0" → "192.168.1.5"
                    let plain = "\(host)".split(separator: "%").first.map(String.init) ?? "\(host)"
                    tell(Address(host: plain, port: port.rawValue))
                case .failed, .cancelled: tell(nil)
                default: break
                }
            }
            c.start(queue: .main)
            DispatchQueue.main.asyncAfter(deadline: .now() + 5) { tell(nil) }
        }
    }
}
